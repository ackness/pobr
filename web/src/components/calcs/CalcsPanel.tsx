import { useEffect, useMemo, useRef, useState } from 'react';
import { getBackend } from '../../api/backend';
import { formatApiError } from '../../api/error';
import type { Breakdown, CalculateBuildResponse, MinionOutput } from '../../api/types';
import { LedgerView } from '../../app/pages/calcs/LedgerView';
import { colon } from '../../app/text';
import type { BuildSession } from '../../hooks/useBuildSession';
import { useLocalizedNames } from '../../hooks/useLocalizedLines';
import { useSkillName } from '../../hooks/useSkillName';
import { resistanceIds } from '../../lib/calcsPresentation';
import { bindT, type Lang } from '../../lib/i18n';
import { mainMinion } from '../../lib/mainMinion';
import { defaultMetric } from '../../lib/metricSelection';
import { formatStat, metricMeaning, statMap } from '../../lib/statDisplay';
import { detailKind, detailEmptyKey, StatDetailCache } from '../../lib/statDetails';
import { AppButton, AppSelectControl } from '../shared/controls';
import { PageHeader } from '../shared/PageHeader';
import { Tabs, TabsList, TabsTrigger, TabsContent } from '../ui/tabs';
import { calcsLabel, statNameLabel } from './calcsLabels';
import { AttributionView } from './AttributionView';
import { BreakdownTable } from './BreakdownTable';
import { CalcSectionGrid } from './CalcSectionGrid';
import { FullDpsView } from './FullDpsView';
import { SkillMetricsView } from './SkillMetricsView';
import './calcs.css';

export { AttributionView, BreakdownTable, FullDpsView };
export { ModLines } from './ModLines';

interface Props {
  session: BuildSession;
  lang: Lang;
  /** Display only; requests and mutations still use the current session. */
  settledCalc?: CalculateBuildResponse | null;
  /** Sidebar click jump target: breakdown to expand (fresh object identity on every click triggers the effect). */
  focus?: { id: string } | null;
  /** Callback after consuming the jump target (parent clears `focus` so switching back does not re-scroll). */
  onFocusConsumed?: () => void;
}

/** One actor in the picker: a minion's index alone can repeat across recalculations of a changed build. */
function actorKey(minion: MinionOutput) {
  return `${minion.index}:${minion.minion_id}:${minion.summoned_by}`;
}

/**
 * The actor Calcs follows: the calculated skill's minion, else the player. Null without a result, so
 * minion → failed calculation → player skill still changes the key and moves the view to the player.
 */
export function followedActorKey(calc: CalculateBuildResponse | null): string | null {
  if (!calc) return null;
  const main = mainMinion(calc);
  return main ? actorKey(main) : 'player';
}

function openingMinion(calc: CalculateBuildResponse | null, focus: Props['focus']): MinionOutput | undefined {
  if (focus && focus.id !== 'skill-metrics' && focus.id !== 'full-dps' && !/^Minion:/.test(focus.id)) return undefined;
  return mainMinion(calc);
}

export function CalcsPanel({ session, lang, settledCalc, focus, onFocusConsumed }: Props) {
  const tt = bindT(lang);
  const skillName = useSkillName(lang);
  const [view, setView] = useState('metrics');
  const [showDetail, setShowDetail] = useState(false);
  const [category, setCategory] = useState('all');
  const [commonOnly, setCommonOnly] = useState(true);
  const calc = session.calcError ? null : session.calc ?? settledCalc ?? null;
  const [opening] = useState(() => openingMinion(calc, focus));
  const [openState, setOpen] = useState<string | null>(() => opening
    ? defaultMetric(Object.entries(opening.stats).map(([id, value]) => ({ id, value })), true)
    : defaultMetric(calc?.stats ?? [], !!calc?.main_skill));
  const [actorState, setActorState] = useState(() => ({
    key: opening ? actorKey(opening) : 'player',
    chosen: false,
  }));
  const [lastFollowedActor, setLastFollowedActor] = useState(() => followedActorKey(calc));
  const detailHeading = useRef<HTMLHeadingElement>(null);
  const focusMinionDetail = useRef(false);
  const chooseActor = (key: string) => setActorState({ key, chosen: true });
  // Follow the calculated skill's minion across subsequent results until the player picks an actor or
  // arrives from a specific stat. Resolved synchronously during render to avoid cascading effects.
  const mainMinionKey = followedActorKey(calc);
  let actor = actorState.key;
  let actorChanged = false;
  if (mainMinionKey !== lastFollowedActor) {
    setLastFollowedActor(mainMinionKey);
    if (!actorState.chosen && mainMinionKey !== null && actor !== mainMinionKey) {
      actor = mainMinionKey;
      setActorState({ key: mainMinionKey, chosen: false });
      actorChanged = true;
    }
  }
  const selectedMinion = calc?.minions?.find(minion => actorKey(minion) === actor);
  if (calc && actor !== 'player' && !selectedMinion) {
    actor = 'player';
    setActorState({ key: 'player', chosen: actorState.chosen });
    actorChanged = true;
  }
  if (actorChanged && openState !== null) setOpen(null);
  const effectiveOpen = actorChanged ? null : openState;
  const open = useMemo(() => {
    if (!calc || session.busy || focus) return effectiveOpen;
    const stats = selectedMinion ? Object.entries(selectedMinion.stats).map(([id, value]) => ({ id, value })) : calc.stats;
    if (effectiveOpen !== null && stats.some(stat => stat.id === effectiveOpen)) return effectiveOpen;
    return defaultMetric(stats, !!(selectedMinion?.skill_id ?? calc.main_skill));
  }, [calc, selectedMinion, session.busy, focus, effectiveOpen]);
  // Minion names by game variety id; English without a MonsterVarieties.Name record.
  const minionNames = useLocalizedNames(useMemo(() => (calc?.minions ?? []).map(minion =>
    ({ kind: 'monster' as const, id: minion.monster_variety_id, name: minion.name })), [calc?.minions]), lang);
  const minionName = (minion: MinionOutput) => minionNames[minion.index] ?? minion.name;
  const actorBreakdowns = selectedMinion?.breakdowns ?? calc?.breakdowns ?? {};
  useEffect(() => {
    if (!focusMinionDetail.current || !selectedMinion || !open) return;
    focusMinionDetail.current = false;
    detailHeading.current?.focus({ preventScroll: true });
  }, [selectedMinion, open]);
  const cache = useRef(new StatDetailCache());
  const relatedCache = useRef(new WeakMap<CalculateBuildResponse, Record<string, Record<string, Breakdown>>>());
  const [loaded, setLoaded] = useState<{ calc: typeof calc; id: string; actor: string; detail: Breakdown | null; related?: Record<string, Breakdown>; error?: string } | null>(null);
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    if (!calc || session.busy || view !== 'metrics' || !open || detailKind(selectedMinion ?? calc, open) === 'none' || (actorBreakdowns[open] && resistanceIds(open).every(id => actorBreakdowns[id]))) return;
    const request = session.currentRequest();
    if (!request) return;
    let cancelled = false;
    cache.current.load(calc, `${actor}:${open}`, async () => {
      const result = await (await getBackend()).calculateBuild({ ...request, breakdowns: [open, ...resistanceIds(open)], breakdown_actor: selectedMinion ? { kind: 'minion', index: selectedMinion.index } : { kind: 'player' } });
      const related = (selectedMinion ? result.minions?.find(minion => minion.index === selectedMinion.index)?.breakdowns : result.breakdowns) ?? {};
      const actors = relatedCache.current.get(calc) ?? {};
      actors[actor] = { ...actors[actor], ...related };
      relatedCache.current.set(calc, actors);
      return related[open] ?? null;
    }).then(detail => {
      if (!cancelled) setLoaded({ calc, id: open, actor, detail, related: relatedCache.current.get(calc)?.[actor] });
    }).catch(error => {
      if (!cancelled) setLoaded({ calc, id: open, actor, detail: null, error: formatApiError(error) });
    });
    return () => { cancelled = true; };
  }, [calc, open, actor, selectedMinion, actorBreakdowns, session.currentRequest, session.busy, retry, view]);

  // Sidebar jump: expand target breakdown and scroll into view after render commits.
  // Clear `focus` in parent right after consuming—otherwise switching tabs away and back remounts
  // with stale `focus`, re-triggering `scrollIntoView` and jumping the layout.
  useEffect(() => {
    if (!focus) return;
    const targetView = focus.id === 'skill-metrics' ? 'skills' : focus.id === 'full-dps' ? 'full-dps' : 'metrics';
    const minionFocus = /^Minion:(\d+):(.+)$/.exec(focus.id);
    const stat = minionFocus?.[2] ?? focus.id;
    setView(targetView);
    setShowDetail(targetView === 'metrics');
    setCategory('all');
    setCommonOnly(false);
    setQuery('');
    if (targetView === 'metrics') {
      const minion = minionFocus && calc?.minions?.find(row => row.index === Number(minionFocus[1]));
      chooseActor(minion ? actorKey(minion) : 'player');
      setOpen(stat);
    }
    const frame = requestAnimationFrame(() => {
      const target = document.getElementById(targetView === 'skills' ? 'skill-metrics-heading' : targetView === 'full-dps' ? 'full-dps-heading' : 'calcs-detail-heading');
      target?.focus({ preventScroll: true });
      target?.scrollIntoView({ block: 'start', behavior: 'smooth' });
      onFocusConsumed?.();
    });
    return () => cancelAnimationFrame(frame);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus]);

  const [query, setQuery] = useState('');

  const values = selectedMinion ? new Map(Object.entries(selectedMinion.stats)) : statMap(calc?.stats ?? []);
  // A missing poison also has a zero cap; only a calculated poison uses it as no limit.
  const unboundedPoison = values.get('PoisonStacksMax') === 0 && (values.get('PoisonChance') ?? 0) > 0;
  const metricValue = (name: string) => name === 'PoisonStacksMax' && unboundedPoison
    ? '∞' : formatStat(name, values.get(name) ?? null, lang);
  const actorName = selectedMinion ? `${tt('minion.title')} · ${minionName(selectedMinion) || tt('minion.unavailable')} #${selectedMinion.index + 1}` : tt('minion.player');
  const actorLabel = tt('calcs.actorEyebrow').replace('{actor}', actorName);
  const actorPicker = (calc?.minions?.length ?? 0) > 0 && <label className="calcs-actor-picker">
    <span>{tt('minion.actor')}</span>
    <AppSelectControl aria-label={tt('minion.actor')} value={selectedMinion ? actorKey(selectedMinion) : 'player'}
      onChange={event => { chooseActor(event.target.value); setOpen(null); }}>
      <option value="player">{tt('minion.player')}</option>
      {(calc?.minions ?? []).map(minion => <option key={actorKey(minion)} value={actorKey(minion)}>
        {tt('minion.title')}{colon(lang)}{minionName(minion) || tt('minion.unavailable')} · {minion.index + 1}
      </option>)}
    </AppSelectControl>
  </label>;
  const detail = (name: string) => {
    const kind = detailKind(selectedMinion ?? calc!, name);
    const current = loaded?.calc === calc && loaded.actor === actor && loaded.id === name ? loaded : null;
    const breakdown = actorBreakdowns[name] ?? current?.detail;
    const emptyKey = detailEmptyKey(kind, values.get(name), breakdown);
    if (session.busy && !breakdown) return <p role="status" className="breakdown-detail">{calcsLabel(lang, 'stale')}</p>;
    return kind === 'none' ? <p className="breakdown-detail" role="status">{tt('calcs.noBreakdown')}</p>
      : breakdown ? emptyKey ? <p className="breakdown-detail" role="status">{tt(emptyKey)}</p>
        : <BreakdownTable breakdown={breakdown} lang={lang} stat={name} unboundedStacks={unboundedPoison && name.startsWith('Poison')} values={values} related={{ ...actorBreakdowns, ...current?.related }} onSelect={id => { setOpen(id); detailHeading.current?.focus({ preventScroll: true }); }} />
      : current?.error ? <div className="breakdown-detail" role="alert">{current.error} <AppButton onClick={() => { setLoaded(null); setRetry(value => value + 1); }}>{tt('calcs.retry')}</AppButton></div>
      : <p className="breakdown-detail" role="status">{tt(current ? emptyKey! : 'calcs.loadingDetail')}</p>;
  };

  const calculatedMinion = mainMinion(calc);
  const playerDps = calc?.stats.filter(stat => stat.id === 'CombinedDPS' || stat.id === 'TotalDPS') ?? [];
  const noPlayerDamage = playerDps.length > 0 && playerDps.every(stat => stat.value === 0);
  const minionDamage = !selectedMinion && calculatedMinion && noPlayerDamage && open && values.get(open) === 0
    && (open.endsWith('DPS') || open === 'AverageDamage');
  const skillId = selectedMinion?.skill_id ?? calc?.main_skill?.skill_id;
  const tabs = [
    ['metrics', calcsLabel(lang, 'metrics')],
    ['skills', tt('calcs.skillMetrics')],
    ['full-dps', calcsLabel(lang, 'fullDps')],
    ['attribution', tt('calcs.attribution')],
    ['ledger', tt('calcs.modifierLedger')],
  ] as const;
  return <section className="ui-page calcs-page calcs-workspace" aria-labelledby="calcs-heading" aria-busy={session.busy}>
    <PageHeader id="calcs-heading" title={tt('calcs.title')} description={calcsLabel(lang, 'detailHint')} />
    <Tabs className="flex-col" value={view} onValueChange={setView}>
      <TabsList variant="line" className="calcs-view-tabs group-data-horizontal/tabs:h-auto" aria-label={tt('calcs.title')}>
        {tabs.map(([value, label]) => <TabsTrigger key={value} className="calcs-view-tab" value={value}>{label}</TabsTrigger>)}
      </TabsList>
      <TabsContent className="min-w-0 w-full" value="metrics">
        {!calc ? <p className="calcs-hint" role={session.calcError ? 'alert' : 'status'}>{session.calcError || calcsLabel(lang, 'noCalc')}</p> : <div className="calcs-explorer" data-detail-open={showDetail || undefined}>
          <div className="calcs-metric-browser" id="calcs-metric-browser" tabIndex={-1}>
            <div className="calcs-context-bar" aria-label={calcsLabel(lang, 'context')}>
              {actorPicker || <strong>{actorLabel}</strong>}
              {skillId && <span>{tt('calcs.skill')}{colon(lang)}<strong>{skillName(skillId)}</strong></span>}
              {session.busy && <span role="status">{calcsLabel(lang, 'stale')}</span>}
            </div>
            <CalcSectionGrid calc={calc} selectedMinion={selectedMinion} lang={lang}
              query={query} setQuery={setQuery} category={category} setCategory={setCategory}
              commonOnly={commonOnly} setCommonOnly={setCommonOnly} open={open}
              metricValue={metricValue} onSelect={name => {
                setOpen(name);
                setShowDetail(true);
                requestAnimationFrame(() => detailHeading.current?.focus());
              }} />
          </div>
          <section id="calcs-detail" className="calcs-detail-pane" data-empty={!open || undefined} aria-labelledby="calcs-detail-heading">
            <div className="calcs-detail-header">
              <AppButton className="calcs-back-to-list" onClick={() => {
                setShowDetail(false);
                requestAnimationFrame(() => {
                  const browser = document.getElementById('calcs-metric-browser');
                  const selected = open && document.getElementById(`breakdown-${open}`);
                  (selected || browser)?.focus();
                });
              }}>{calcsLabel(lang, 'back')}</AppButton>
              {open && <p className="calcs-eyebrow">{actorLabel}</p>}
              <h3 id="calcs-detail-heading" ref={detailHeading} tabIndex={-1}>{open ? statNameLabel(lang, open) : calcsLabel(lang, 'choose')}</h3>
              {open && <div className="calcs-detail-value"><strong>{metricValue(open)}</strong></div>}
              {open && metricMeaning(open, lang) && <p className="metric-meaning">{metricMeaning(open, lang)}</p>}
            </div>
            {minionDamage && <div className="calcs-minion-damage">
              <p className="breakdown-note">{tt('calcs.minionDamage').replace('{skill}', skillName(calc!.main_skill?.skill_id ?? calculatedMinion.summoned_by))}</p>
              <AppButton onClick={() => {
                focusMinionDetail.current = true;
                chooseActor(actorKey(calculatedMinion));
                setOpen(defaultMetric(Object.entries(calculatedMinion.stats).map(([id, value]) => ({ id, value })), !!(calculatedMinion.skill_id ?? calc?.main_skill)));
              }}>{tt('calcs.viewMinion').replace('{minion}', minionName(calculatedMinion) || tt('minion.unavailable'))}</AppButton>
            </div>}
            {open && detail(open)}
          </section>
        </div>}
      </TabsContent>
      <TabsContent className="min-w-0 w-full" value="skills"><SkillMetricsView session={session} lang={lang} /></TabsContent>
      <TabsContent className="min-w-0 w-full" value="full-dps">
        {session.busy && <p role="status" className="calcs-hint">{calcsLabel(lang, 'stale')}</p>}
        <FullDpsView calc={calc} lang={lang} />
      </TabsContent>
      <TabsContent className="min-w-0 w-full" value="attribution"><AttributionView session={session} lang={lang} /></TabsContent>
      <TabsContent className="min-w-0 w-full" value="ledger"><LedgerView session={session} lang={lang} /></TabsContent>
    </Tabs>
  </section>;
}
