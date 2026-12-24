import { DisclosureChevron } from '../components/shared/DisclosureChevron';
import { ComparisonBaseline } from './ComparisonBaseline';
import { EnergyTriggerNote } from '../components/config/EnergyTriggerNote';
import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { ChevronRight, CircleAlert, CircleCheck, Pin } from 'lucide-react';
import type { EnemyTier, MainSkillInfo } from '../api/types';
import type { BuildSession } from '../hooks/useBuildSession';
import { useMainMinion } from '../hooks/useMainMinion';
import { useSkillCatalog } from '../hooks/useSkillName';
import { MAIN_MINION_DPS, minionDpsNote } from '../lib/mainMinion';
import { skillDisplayName } from '../lib/skillNames';
import { buildEventNote } from '../lib/buildEvent';
import { formatNumber, STAT_SECTIONS, statRowLabel, statSectionLabel, formatStatValue, statMap, formatStat } from '../lib/statDisplay';
import { detailKind } from '../lib/statDetails';
import { bindT, damageTypeLabel, enemyTierLabel, statNameLabel, type Lang } from '../lib/i18n';
import { AppSelect } from '../components/shared/AppSelect';
import { deriveFindings } from './findings';
import { AnimatedNumber } from './motion/AnimatedNumber';
import { resolveEnemyTier } from './enemy';
import { statColor, statLabel } from './inspector/statId';
import { computeStatChanges, percentText, type StatChange } from './motion/statChanges';
import type { SettledCalc } from './motion/useSettledCalc';
import type { Route } from './routes';
import { readPreference, uiStorageKey, writePreference } from '../lib/sessionStorage';
import { calculationVersion } from './calculationVersion';
import { colon } from './text';
import { activeSkillEffects } from '../lib/skillSelection';
import { calculatedSkillOptions } from './calculatedSkillOptions';
import { useSkillMetrics } from './pages/skills/useSkillMetrics';
import { headlineRows, hideDuplicateRow, resistanceDetailSuffix } from './railStats';

const COLLAPSED_KEY = uiStorageKey('pobr-rail-collapsed');
const TIERS: EnemyTier[] = ['none', 'boss', 'pinnacle', 'uber'];
const DAMAGE_COLOR: Record<string, string> = {
  Physical: 'var(--color-physical)', Fire: 'var(--color-fire)', Cold: 'var(--color-cold)',
  Lightning: 'var(--color-lightning)', Chaos: 'var(--color-chaos)',
};
/** Sections people open on purpose; the rest of the rail is what an edit usually moves. */
const DEFAULT_COLLAPSED = STAT_SECTIONS.map(section => section.id);
const CHIP_MS = 4000;

function readCollapsed(): string[] {
  const raw = readPreference(COLLAPSED_KEY);
  if (raw === null) return DEFAULT_COLLAPSED;
  try {
    const value = JSON.parse(raw); return Array.isArray(value) ? value.filter(item => typeof item === 'string') : DEFAULT_COLLAPSED;
  } catch { return DEFAULT_COLLAPSED; }
}

/** A value that is only meaningful for a moment after an edit, such as the "+5.8%" next to the headline. */
function useRecent<T>(value: T | undefined, ms: number): T | undefined {
  const [shown, setShown] = useState<T | undefined>(undefined);
  useEffect(() => {
    setShown(value);
    if (value === undefined) return;
    const timer = setTimeout(() => setShown(undefined), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return shown;
}

interface RowProps { stat?: string; label: string; value: ReactNode; color?: string; change?: StatChange; onOpen?: () => void; pin?: { on: boolean; toggle: () => void; label: string } }
/** One result. If an edit just moved it, a tinted wash says so; if there is a calculation behind it, it opens; a pin keeps it at the top. */
function Row({ stat, label, value, color, change, onOpen, pin }: RowProps) {
  const content = <>
    {change && <span key={`${change.before}>${change.after}`} className="rail-flash" data-tone={change.tone} aria-hidden="true" />}
    <span className="rail-label">{label}</span><span className="rail-value" style={color ? { color } : undefined}>{value}</span></>;
  const row = onOpen ? <button type="button" className="rail-row is-link" data-stat={stat} onClick={onOpen}>{content}</button> : <div className="rail-row" data-stat={stat}>{content}</div>;
  // The pin is for the pointer; the keyboard pins from the inspector, so it adds no tab stops to a long list.
  return pin ? <div className="rail-item">{row}<button type="button" className="rail-pin" tabIndex={-1} aria-pressed={pin.on} aria-label={pin.label} onClick={pin.toggle}><Pin /></button></div> : row;
}

interface Shared { route?: Route; session: BuildSession; view: SettledCalc; lang: Lang; onStatClick: (id: string) => void }
type MainMinion = ReturnType<typeof useMainMinion>;

function Headline({ route, session, view, lang, onStatClick, changes, onNavigate, minion }: Shared & { changes: Map<string, StatChange>; onNavigate: (route: Route) => void; minion: MainMinion }) {
  const tt = bindT(lang);
  const catalog = useSkillCatalog();
  const calc = view.calc;
  const skillMetrics = useSkillMetrics(session, true);
  const groups = session.socketGroups;
  const selected = session.calcParams.main_socket_group;
  const mainSkill: MainSkillInfo | null = calc && selected !== undefined ? calc.main_skill : null;
  const findings = useMemo(
    () => deriveFindings(calc, groups.length > 0, {
      socketGroups: groups,
      squireItems: session.squireItems,
      importWarnings: session.build?.import_warnings,
      configInputs: session.calcParams.config_inputs,
    }),
    [calc, groups, session.squireItems, session.build?.import_warnings, session.calcParams.config_inputs],
  );
  // A summoner build is judged by its minion: the player's own damage moves to a secondary row.
  const chip = useRecent(changes.get(minion ? MAIN_MINION_DPS : 'CombinedDPS'), CHIP_MS);
  const enemy = resolveEnemyTier(session.calcParams.enemy_tier, session.calcParams.config_inputs);
  const name = (skillId: string) => skillDisplayName(skillId, lang, catalog);
  const open = (id: string) => calc && detailKind(calc, id) !== 'none' ? () => onStatClick(id) : undefined;
  const toOverview = () => { onNavigate('overview'); requestAnimationFrame(() => requestAnimationFrame(() => document.getElementById('ov-findings')?.scrollIntoView({ block: 'start', behavior: 'smooth' }))); };
  const numberOf = (value: number) => (shown: number | null) => formatStatValue(shown ?? value, 'float2');
  const selectedGroup = selected !== undefined ? groups[selected] : undefined;
  const selectedEffects = selectedGroup ? activeSkillEffects(selectedGroup, catalog) : [];
  return <div className="rail-headline">
    {groups.length > 0 && <div className="rail-skill-picker"><span>{tt('sidebar.mainSkill')}</span><AppSelect ariaLabel={tt('sidebar.mainSkill')} value={selected === undefined ? '' : String(selected)} placeholder={tt('sidebar.unselected')}
      disabled={session.busy} onChange={value => session.updateParams({ main_socket_group: Number(value) })}
      options={calculatedSkillOptions(groups, catalog, skillMetrics && skillMetrics.revision === session.socketGroupRevision ? skillMetrics.skills : [], calc, lang)} />
      {selectedGroup && selectedEffects.length > 1 && <AppSelect ariaLabel={tt('skills.effect')} value={String(Math.min(Math.max(selectedGroup.main_active_skill ?? 1, 1), selectedEffects.length))} disabled={session.busy}
        options={selectedEffects.map((effect, index) => ({ value: String(index + 1), label: `${index + 1} · ${name(effect.skillId)}` }))}
        onChange={value => session.setSocketGroups(groups.map((group, index) => index === selected ? { ...group, main_active_skill: Number(value) } : group))} />}</div>}
    <div className="rail-scenario"><span>{tt('compare.enemy')}</span>
      <AppSelect ariaLabel={tt('compare.enemy')} value={enemy === 'custom' ? '' : enemy} placeholder={tt('common.custom')} disabled={session.busy}
        onChange={tier => session.updateParams({ enemy_tier: tier as EnemyTier })} options={TIERS.map(tier => ({ value: tier, label: enemyTierLabel(lang, tier) }))} /></div>
    <EnergyTriggerNote calc={calc} groups={groups} lang={lang} className="mx-4" />
    {route !== 'overview' && calc && groups.length > 0 && <button type="button" className="rail-health" title={tt('sidebar.viewOverview')} data-state={findings.length === 0 ? 'ok' : findings.some(item => item.severity === 'bad') ? 'bad' : 'warn'} onClick={toOverview}>
      {findings.length === 0 ? <CircleCheck /> : <CircleAlert />}
      <span>{findings.length === 0 ? tt('sidebar.noFindings') : tt('sidebar.findingsCount', { count: findings.length })}<small>{tt('sidebar.viewOverview')}</small></span>
      <ChevronRight /></button>}
    {groups.length === 0 && <p className="rail-empty">{tt('sidebar.addSkill')}</p>}
    {groups.length > 0 && !mainSkill && !minion && <p className="rail-empty">{calc?.main_event
      ? buildEventNote(calc.main_event.event, lang) : view.stale && !calc ? tt('build.calculating') : tt('sidebar.noMainSkill')}</p>}
    {mainSkill && mainSkill.group_index !== selected && <p className="rail-empty">{tt('sidebar.computedSkill')}{colon(lang)}{name(mainSkill.skill_id)}</p>}
    {minion && (() => {
      const id = `Minion:${minion.minion.index}:TotalDPS`;
      const value = <AnimatedNumber value={minion.minion.dps} format={numberOf(minion.minion.dps)} />;
      const limit = calc?.stats.find(stat => stat.id === 'ActiveMinionLimit')?.value;
      return <>
        <div className="rail-hero" data-stat="MainMinionDPS">
          <span className="rail-hero-label">{tt('sidebar.minionHitDps')}</span>
          <div className="rail-hero-line">
            {detailKind(minion.minion, 'TotalDPS') !== 'none'
              ? <button type="button" className="rail-hero-value is-link" onClick={() => onStatClick(id)}>{value}</button>
              : <strong className="rail-hero-value">{value}</strong>}
            {chip && <span className="rail-chip" data-tone={chip.tone} role="status">{percentText(chip)}</span>}
          </div>
          <span className="rail-hero-note">{minionDpsNote(lang, minion.name, limit)}</span>
        </div>
        {mainSkill && mainSkill.combined_dps > 0 && <Row stat="CombinedDPS" label={tt('sidebar.playerCombinedDps')} change={changes.get('CombinedDPS')}
          value={<AnimatedNumber value={mainSkill.combined_dps} format={numberOf(mainSkill.combined_dps)} />} onOpen={open('CombinedDPS')} />}
      </>;
    })()}
    {mainSkill && !minion && <>
      <div className="rail-hero" data-stat="CombinedDPS">
        <span className="rail-hero-label">{tt('sidebar.combinedDps')}</span>
        <div className="rail-hero-line">
          {open('CombinedDPS')
            ? <button type="button" className="rail-hero-value is-link" onClick={open('CombinedDPS')}><AnimatedNumber value={mainSkill.combined_dps} format={numberOf(mainSkill.combined_dps)} /></button>
            : <strong className="rail-hero-value"><AnimatedNumber value={mainSkill.combined_dps} format={numberOf(mainSkill.combined_dps)} /></strong>}
          {chip && <span className="rail-chip" data-tone={chip.tone} role="status">{percentText(chip)}</span>}
        </div>
        <EnergyTriggerNote trigger={calc?.unmodelled_meta_trigger} catalog={catalog} lang={lang} />
      </div>
    </>}
  </div>;
}

function DamageShare({ mainSkill, lang }: { mainSkill: MainSkillInfo; lang: Lang }) {
  const tt = bindT(lang);
  const total = mainSkill.hit_damage.reduce((sum, part) => sum + part.avg, 0);
  const parts = [...mainSkill.hit_damage].filter(part => part.avg > 0).sort((a, b) => b.avg - a.avg);
  return <>{total > 0 && <div className="rail-share" role="list" aria-label={tt('sidebar.damageShare')}>
        <div className="rail-share-bar" aria-hidden="true">{parts.map(part => <span key={part.damage_type} style={{ flexGrow: part.avg, background: DAMAGE_COLOR[part.damage_type] ?? 'var(--primary)' }} />)}</div>
        {parts.map(part => <div className="rail-share-row" role="listitem" key={part.damage_type}>
          <span className="rail-share-dot" style={{ background: DAMAGE_COLOR[part.damage_type] ?? 'var(--primary)' }} />
          <span className="rail-label">{damageTypeLabel(lang, part.damage_type)}</span>
          <span className="rail-value">{formatNumber((part.avg / total) * 100, 1, 1)}%</span>
        </div>)}
      </div>}</>;
}

/** The main minion's defences; its damage is the headline above. */
function Minion({ lang, onStatClick, main }: Pick<Shared, 'lang' | 'onStatClick'> & { main: MainMinion }) {
  const tt = bindT(lang);
  if (!main) return null;
  const { minion, name } = main;
  const values: Array<[string, number]> = [['Life', minion.life], ['EnergyShield', minion.energy_shield], ['Armour', minion.armour], ['Evasion', minion.evasion]];
  return <section className="rail-section"><h3 className="rail-title">{tt('minion.title')} · {name}</h3>
    {values.map(([stat, value]) => <Row key={stat} label={statNameLabel(lang, stat)} value={formatStatValue(value, 'float2')}
      onOpen={detailKind(minion, stat) !== 'none' ? () => onStatClick(`Minion:${minion.index}:${stat}`) : undefined} />)}
  </section>;
}

/** The numbers every edit changes. They stay on screen so cause and effect are never a page apart. */
export function ResultsRail({ route, session, view, lang, onStatClick, onNavigate, onOpenImport, pinned, onTogglePin }: Shared & { onNavigate: (route: Route) => void; onOpenImport: () => void; pinned: readonly string[]; onTogglePin: (id: string) => void }) {
  const tt = bindT(lang);
  const calc = view.calc;
  const values = useMemo(() => calc ? statMap(calc.stats) : null, [calc]);
  const changes = useMemo(() => computeStatChanges(view.previous?.stats ?? null, calc?.stats ?? []), [view.previous, calc]);
  const minion = useMainMinion(calc, lang);
  const [collapsed, setCollapsed] = useState(readCollapsed);
  const toggle = (key: string) => setCollapsed(previous => {
    const next = previous.includes(key) ? previous.filter(item => item !== key) : [...previous, key];
    writePreference(COLLAPSED_KEY, JSON.stringify(next));
    return next;
  });
  const pinFor = (id: string) => ({ on: pinned.includes(id), toggle: () => onTogglePin(id), label: tt(pinned.includes(id) ? 'sidebar.unpinStat' : 'sidebar.pinStat', { stat: statLabel(lang, id) }) });
  const essentials = values ? headlineRows(values) : [];
  const pinnedRows = values ? pinned.filter(id => values.has(id)) : [];
  const version = calculationVersion(lang, calc?.provenance?.data_version ?? session.dataVersion, calc?.provenance?.engine_version, session.calcMs);
  if (!session.hasBuildContent && session.socketGroups.length === 0) return <aside id="character-stats" className="shell-rail-content" aria-label={tt('shell.characterStats')}>
    <p className="rail-empty">{bindT(lang)('sidebar.emptyBuildHint')}</p>
    <button type="button" className="rail-link" onClick={onOpenImport}>{tt('sidebar.importCreate')}<ChevronRight /></button>
  </aside>;
  const formatRailStat = (id: string) => (shown: number | null | undefined) => {
    const val = shown ?? null;
    const base = formatStat(id, val, lang);
    const extra = resistanceDetailSuffix(id, val, values, v => formatStat(id, v, lang));
    return extra ? `${base}${extra}` : base;
  };
  return <aside id="character-stats" className="shell-rail-content" data-stale={view.stale || undefined} aria-label={tt('shell.characterStats')}>
    <ComparisonBaseline session={session} lang={lang} onNavigate={onNavigate} />
    <Headline route={route} session={session} view={view} lang={lang} onStatClick={onStatClick} changes={changes} onNavigate={onNavigate} minion={minion} />
    {essentials.length > 0 && <section className="rail-section rail-essentials">
      {essentials.map(id => <Row key={id} stat={id} label={statLabel(lang, id)} color={statColor(id)} change={changes.get(id)}
        value={<AnimatedNumber value={values?.get(id)} format={formatRailStat(id)} />}
        onOpen={calc && detailKind(calc, id) !== 'none' ? () => onStatClick(id) : undefined} />)}
    </section>}
    <Minion lang={lang} onStatClick={onStatClick} main={minion} />
    {calc && <button type="button" className="rail-link" onClick={() => onStatClick('skill-metrics')}>{bindT(lang)('sidebar.skillValuesLink')}<ChevronRight /></button>}
    {pinnedRows.length > 0 && <section className="rail-section rail-pinned"><h3 className="rail-title"><span>{tt('sidebar.pinned')}</span></h3>
      {pinnedRows.map(id => <Row key={id} stat={id} label={statLabel(lang, id)} color={statColor(id)} change={changes.get(id)} pin={pinFor(id)}
        value={<AnimatedNumber value={values?.get(id)} format={formatRailStat(id)} />}
        onOpen={calc && detailKind(calc, id) !== 'none' ? () => onStatClick(id) : undefined} />)}</section>}
    {STAT_SECTIONS.map(section => {
      if (section.requiresSkill && (session.calcParams.main_socket_group === undefined || !calc?.main_skill)) return null;
      // A summoning skill's own offence rows (zero damage, its cast rate) would read as the minion's.
      if (section.playerDamage && minion && !((calc?.main_skill?.combined_dps ?? 0) > 0)) return null;
      const rows = section.rows.filter(row => {
        if (!values) return false;
        const value = values.get(row.id);
        if (essentials.includes(row.id) || hideDuplicateRow(row.id, values)) return false;
        if (row.id === 'QuantityMultiplier' && value === 1) return false;
        if (['WithIgniteDPS', 'WithBleedDPS', 'WithPoisonDPS', 'WithDotDPS'].includes(row.id) && typeof value === 'number'
          && [calc?.main_skill?.combined_dps, calc?.main_skill?.hit_dps, values.get('CombinedDPS'), values.get('TotalDPS')].includes(value)) return false;
        return value !== undefined && !(row.hideZero && (value === 0 || value === null));
      });
      if (rows.length === 0 && !(section.playerDamage && calc?.main_skill)) return null;
      const key = section.id;
      const folded = collapsed.includes(key);
      return <section key={key} className="rail-section" data-folded={folded || undefined}>
        <h3 className="rail-title"><button type="button" className="disclosure" data-disclosure-level="small" aria-expanded={!folded} onClick={() => toggle(key)}><DisclosureChevron />{statSectionLabel(lang, section)}</button></h3>
        <div className="rail-fold" data-open={!folded || undefined} inert={folded || undefined}><div>
          {section.playerDamage && calc?.main_skill && !minion && <DamageShare mainSkill={calc.main_skill} lang={lang} />}
          {rows.map(row => <Row key={row.id} stat={row.id} label={row.id === 'TotalDotDPS' ? bindT(lang)('sidebar.dotDps') : statRowLabel(lang, row.id)} color={row.colorVar ? `var(--${row.colorVar})` : undefined} change={changes.get(row.id)} pin={pinFor(row.id)}
            value={<AnimatedNumber value={values?.get(row.id)} format={shown => formatStat(row.id, shown, lang)} />}
            onOpen={calc && detailKind(calc, row.id) !== 'none' ? () => onStatClick(row.id) : undefined} />)}
        </div></div>
      </section>;
    })}
    {version && <footer className="rail-foot">{version}</footer>}
  </aside>;
}
