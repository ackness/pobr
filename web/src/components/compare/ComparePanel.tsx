import { Share2 } from 'lucide-react';
import { encounterTierLabel } from '../../lib/configEncounter';
import { buildDisplayName, stageDisplayName } from '../../lib/workspaceNames';
import { AppButton, AppInput, AppSelectControl } from '../shared/controls';
import { useAppDialogs } from '../shared/AppDialogs';
import { useSessionAction } from '../shared/useSessionAction';
import { Tabs, TabsList, TabsPanel, TabsTab } from '@ui-sdk/react/tabs';
import { useEffect, useMemo, useState } from 'react';
import type { BuildSession } from '../../hooks/useBuildSession';
import { toRequest } from '../../hooks/useBuildSession';
import { useSkillCatalog } from '../../hooks/useSkillName';
import { formatApiError } from '../../api/error';
import { isUnsupportedTreeVersion } from '../../api/import';
import type { SocketGroupInput } from '../../api/types';
import { compareBuilds, comparisonGemForm, hasComparisonSource, isPercentageStat, defaultCompareSides, configDifferences, copySection, formatComparisonDelta, itemDifferences, skillDifferences, weaponDifferences, type ConfigBasis, type CopySection } from '../../lib/compare';
import { formatWeaponSetRestriction, hasThirdWeaponSet } from '../../lib/weaponSets';
import { bindT, slotLabel, statCategoryLabel, statNameLabel, t, type Lang } from '../../lib/i18n';
import { activeSkillEffects } from '../../lib/skillSelection';
import { skillDisplayName } from '../../lib/skillNames';
import { displayStatDefinition, formatSignedNumber, STAT_SECTIONS, statFormat, formatStatValue, type StatFormat, statRowLabel, statSectionLabel } from '../../lib/statDisplay';
import { UnincludedModifiers } from '../shared/UnincludedModifiers';
import { PageHeader } from '../shared/PageHeader';
import { Button } from '../ui/button';
import { colon } from '../../app/text';
import { useNavigateToPage } from '../../app/pages/navigate';
import { COMPARE_TABS, defaultCompareTab, deltaTone, headlineDeltas, signedPercent, summaryLine, treeDifferenceCount, type CompareTab, type DiffCounts } from '../../app/pages/compare/summary';
import './compare.css';
import { TreeComparison } from './TreeComparison';
import { ItemDisplay } from '../items/ItemDisplay';
import { ConfigComparison } from './ConfigComparison';
import { classDisplayName } from '../../lib/nativeDisplayNames';
import { baselineTime } from '../../lib/comparisonBaseline';
import { headlineDpsStat, mainMinion, minionDpsNote } from '../../lib/mainMinion';
import { useLocalizedNames } from '../../hooks/useLocalizedLines';

function formatComparisonValue(value: number, format: StatFormat, lang: Lang, unrounded: boolean) {
  if (!unrounded) return formatStatValue(value, format, lang);
  if (format === 'modifier' || format === 'chanceMultiplier') {
    const percent = (value - 1) * 100;
    return `${format === 'modifier' && percent >= 0 ? '+' : ''}${percent}%`;
  }
  return `${value}${format === 'percent' ? '%' : ''}`;
}

function comparisonDelta(delta: number | null, format: StatFormat, lang: Lang, unrounded: boolean) {
  if (!unrounded || delta === null) return formatComparisonDelta(delta, format, lang);
  const value = format === 'modifier' || format === 'chanceMultiplier' ? delta * 100 : delta;
  return `${value > 0 ? '+' : ''}${value}${isPercentageStat(format) ? t(lang, 'compare.pointUnit') : ''}`;
}

export function ComparePanel({ session, lang, onShare }: { session: BuildSession; lang: Lang; onShare?: () => void }) {
  const goTo = useNavigateToPage();
  const tt = bindT(lang);
  const dialogs = useAppDialogs(lang);
  const captureAction = useSessionAction(session);
  const catalog = useSkillCatalog();
  const entries = useMemo(() => session.workspace?.builds.flatMap((build, buildIndex) => build.stages.map((stage, stageIndex) => ({
    buildId: build.id, stageId: stage.id, saved: stage.saved, drafts: stage.drafts,
    label: `${buildDisplayName(build, buildIndex, lang)} / ${stageDisplayName(stage, stageIndex, lang)}`,
  }))) ?? [], [session.workspace, lang]);
  const build = session.workspace?.builds.find(build => build.id === session.workspace?.activeBuild);
  const active = build?.activeStage;
  const baseline = build?.baseline ? {
    buildId: build.id, stageId: `baseline:${build.id}`, saved: build.baseline.saved, drafts: {},
    label: tt('compare.baselineOption').replace('{time}', baselineTime(build.baseline.recordedAt, lang)),
  } : undefined;
  const options = baseline ? [baseline, ...entries] : entries;
  const defaults = defaultCompareSides(entries, active, baseline);
  const [aId, setAId] = useState(defaults.a?.stageId);
  const [bId, setBId] = useState(defaults.b?.stageId);
  const [basis, setBasis] = useState<ConfigBasis>('own');
  const [changedOnly, setChangedOnly] = useState(true);
  const [message, setMessage] = useState('');
  const [tab, setTab] = useState<CompareTab | null>(null);
  const a = options.find(entry => entry.stageId === aId) ?? defaults.a;
  const b = options.find(entry => entry.stageId === bId);
  const unsupportedTree = [a, b].some(entry => isUnsupportedTreeVersion(entry?.saved.state.treeVersion, session.treeVersion));
  const key = JSON.stringify([a?.saved.state, b?.saved.state, basis]);
  const [result, setResult] = useState<{ key: string; value?: Awaited<ReturnType<typeof compareBuilds>>; error?: string } | null>(null);
  useEffect(() => {
    if (!a || !b || unsupportedTree) return;
    let cancelled = false;
    compareBuilds(toRequest(a.saved.state), toRequest(b.saved.state), basis)
      .then(value => { if (!cancelled) setResult({ key, value }); })
      .catch(error => { if (!cancelled) setResult({ key, error: formatApiError(error) }); });
    return () => { cancelled = true; };
  }, [key, unsupportedTree]);
  const [unrounded, setUnrounded] = useState(false);
  const current = !unsupportedTree && result?.key === key ? result : null;
  const loading = !current;
  const value = current?.value;
  const drafts = !!a && Object.keys(a.drafts).length > 0;
  const readOnly = !!baseline && (a === baseline || b === baseline);
  const canApply = !!value && !session.busy && a !== b && !drafts && !readOnly;
  const copyLabel = (template: string, title = '') => template.replace(/\{(source|target|section)\}/g, (_, token) =>
    token === 'section' ? title : (token === 'source' ? b : a)?.label ?? '');
  const apply = async (section: CopySection, title: string, trigger: HTMLElement) => {
    if (!a || !b || !canApply || !hasComparisonSource(b.saved.state, section)) return;
    const replacesMainSkill = section.kind === 'skill' && b.saved.state.params.main_socket_group === section.index
      && a.saved.state.params.main_socket_group !== section.index;
    if (hasComparisonSource(a.saved.state, section) || replacesMainSkill) {
      const valid = captureAction();
      const message = copyLabel(tt('compare.confirmCopy'), title);
      const detail = replacesMainSkill ? ` ${tt('compare.confirmMainSkill')}` : '';
      if (!await dialogs.confirm(message + detail, tt('compare.confirmAction'), trigger) || !valid()) return;
    }
    const next = copySection(a.saved.state, b.saved.state, section);
    setMessage(session.applyComparedStage(a, b, next) ? copyLabel(tt('compare.applied')) : tt('compare.stale'));
  };
  const applyButton = (section: CopySection, title: string) => {
    if (readOnly) return null;
    const hasSource = !!b && hasComparisonSource(b.saved.state, section);
    const append = section.kind === 'skill' && !!a && section.index >= a.saved.state.socketGroups.length;
    return <AppButton type="button" className="cmp-copy" disabled={!canApply || !hasSource}
      onClick={event => void apply(section, title, event.currentTarget)}>{copyLabel(tt(!hasSource ? 'compare.emptySource' : append ? 'compare.append' : 'compare.apply'))}</AppButton>;
  };
  const sections = useMemo(() => {
    type Section = { title: string; rows: { id: string; label: string }[] };
    const ordered: Section[] = [{ title: t(lang, 'sidebar.mainSkill'),
      rows: ([['MainMinionDPS', 'sidebar.minionHitDps'], ['MainSkillHitDPS', 'sidebar.hitDps'], ['MainSkillDotDPS', 'sidebar.dotDps'], ['MainSkillCombinedDPS', 'sidebar.combinedDps']] as const)
        .map(([id, label]) => ({ id, label: t(lang, label) })),
    }, ...STAT_SECTIONS.map(section => ({
      title: statSectionLabel(lang, section),
      rows: section.rows.map(({ id }) => ({ id, label: statRowLabel(lang, id) })),
    }))];
    const listed = new Set(ordered.flatMap(section => section.rows.map(row => row.id)));
    const extra = new Map<string, Section>();
    for (const row of value?.stats ?? []) {
      if (listed.has(row.id)) continue;
      const category = displayStatDefinition(row.id)?.category ?? 'Other';
      let section = extra.get(category);
      if (!section) {
        section = { title: statCategoryLabel(lang, category), rows: [] };
        extra.set(category, section);
      }
      section.rows.push({ id: row.id, label: statNameLabel(lang, row.id) });
    }
    return { list: [...ordered, ...extra.values()], appended: new Set([...extra.values()].flatMap(section => section.rows.map(row => row.id))) };
  }, [value, lang]);
  const absent = tt('compare.notSet');
  const hasThirdCompare = Boolean((a && hasThirdWeaponSet(a.saved.state)) || (b && hasThirdWeaponSet(b.saved.state)));
  const skill = (group: SocketGroupInput | undefined, main: boolean, other: SocketGroupInput | undefined) => {
    if (!group) return <p>{absent}</p>;
    const effect = activeSkillEffects(group, catalog)[(group.main_active_skill ?? 1) - 1];
    const weapon = formatWeaponSetRestriction(group, hasThirdCompare, tt('compare.weaponSet'), tt('weapons.none'));
    return <>
      <p>{main && <strong>{tt('sidebar.mainSkill')} · </strong>}{tt(group.enabled ? 'compare.enabled' : 'compare.disabled')}
        {weapon && <> · {weapon}</>}</p>
      <ul>{group.gems.map((gem, index) => {
        const otherGem = other?.gems[index]?.skill_id === gem.skill_id ? other.gems[index] : other?.gems.find(value => value.skill_id === gem.skill_id);
        const form = comparisonGemForm(gem, otherGem, catalog, lang, effect?.gemIndex === index ? effect.skillId : gem.skill_id);
        return <li key={index}>
          <strong>{gem.skill_id ? skillDisplayName(gem.skill_id, lang, catalog, gem.name_spec ?? undefined) : gem.name_spec ? `${gem.name_spec} · ${tt('skills.unresolved')}` : tt('skills.unresolved')}</strong> · {tt(catalog.get(gem.skill_id)?.is_support ? 'compare.support' : 'compare.active')}
          <span> · {tt('compare.level')} {gem.level} · {tt('compare.quality')} {gem.quality}%</span>
          {form && <span> · {form}</span>}
          {(gem.enable_global_1 === false || gem.enable_global_2 === false) && <span> · {tt('compare.disabled')}</span>}
        </li>;
      })}</ul>
      <details><summary className="disclosure">{tt('compare.advanced')}</summary><pre>{JSON.stringify(group, null, 2)}</pre></details>
    </>;
  };
  const textRow = (id: string, title: string, before: string | undefined, after: string | undefined, section: CopySection) => {
    return <article className="compare-difference" key={id} data-item={id}>
      <header><h4>{title}</h4>{applyButton(section, title)}</header>
      <div className="compare-pair">{[before, after].map((text, index) => <div key={index}>
        <strong>{tt(index === 0 ? 'compare.before' : 'compare.after')}</strong>
        {text ? <ItemDisplay rawDetails text={text} lang={lang} /> : <p>{absent}</p>}
      </div>)}</div>
    </article>;
  };
  const stageWord = (side: 'A' | 'B') => tt(side === 'A' ? 'compare.before' : 'compare.after');
  const classNames = session.classNames ?? { classes: {}, ascendancies: {} };
  const identity = (entry: NonNullable<typeof a>) => [`${tt('compare.level')} ${entry.saved.state.character.level}`,
    classDisplayName(classNames, entry.saved.state.character.class_name, lang, 'classes'),
    classDisplayName(classNames, entry.saved.state.character.ascendancy_name, lang, 'ascendancies'),
    `${tt('compare.weaponSet')} ${entry.saved.state.weaponSwap?.active ?? 1}`].filter(Boolean).join(' · ');
  const pick = (side: 'A' | 'B', id: string) => {
    if (side === 'A') setAId(id);
    else setBId(id);
    setTab(null); setMessage('');
  };
  const stagePickers = <div className="cmp-stages">
    {([['A', a], ['B', b]] as const).map(([side, entry]) => <div className="cmp-stage" key={side}>
      <span className="cmp-stage-name"><i className="cmp-mark" data-side={side.toLowerCase()} aria-hidden="true" />{side}</span>
      <AppSelectControl aria-label={stageWord(side)} value={entry?.stageId ?? ''} onChange={event => pick(side, event.target.value)}>
        {side === 'B' && <option value="">{tt('compare.chooseB')}</option>}
        {options.map(option => <option key={option.stageId} value={option.stageId}>{option.label}{baseline && option.stageId === active ? ` · ${tt('compare.current')}` : ''}</option>)}
      </AppSelectControl>
    </div>)}
    <Button variant="ghost" size="sm" aria-label={tt('compare.swap')} disabled={!a || !b} onClick={() => { setAId(b?.stageId); setBId(a?.stageId); setMessage(''); }}>⇄</Button>
  </div>;
  const statDefs = useMemo(() => new Map(sections.list.flatMap(section => section.rows.map(def => [def.id, def] as const))), [sections]);
  const comparedStats = useMemo(() => new Map(value?.stats.map(row => [row.id, row])), [value]);
  const pair = a && b ? { a: a.saved.state, b: b.saved.state } : null;
  const itemChanges = pair ? itemDifferences(pair.a, pair.b) : [];
  const weaponChanges = pair ? weaponDifferences(pair.a, pair.b) : [];
  const skillChanges = pair ? skillDifferences(pair.a, pair.b) : [];
  const configChanges = pair ? [
    ...configDifferences(pair.a, pair.b).map(row => ({ ...row, action: { kind: 'config', key: row.key } as CopySection })),
    { key: tt('compare.enemy'), before: encounterTierLabel(lang, pair.a.params.enemy_tier, pair.a.params.config_inputs), after: encounterTierLabel(lang, pair.b.params.enemy_tier, pair.b.params.config_inputs), action: { kind: 'enemy' } as CopySection },
    { key: tt('compare.mods'), before: pair.a.params.custom_modifier_blocks ?? pair.a.params.extra_modifiers,
      after: pair.b.params.custom_modifier_blocks ?? pair.b.params.extra_modifiers, action: { kind: 'modifiers' } as CopySection },
  ].filter(row => JSON.stringify(row.before) !== JSON.stringify(row.after)) : [];
  const treeChanges = pair ? treeDifferenceCount(pair.a, pair.b) : 0;
  const counts: DiffCounts = {
    stats: value ? value.stats.filter(row => row.changed).length : 0,
    items: itemChanges.length + weaponChanges.length, skills: skillChanges.length, config: configChanges.length, tree: treeChanges,
  };
  const activeTab: CompareTab = tab ?? (value ? defaultCompareTab(counts) : 'stats');
  const tabLabel: Record<CompareTab, string> = { stats: tt('compare.stats'), items: tt('tab.items'), skills: tt('tab.skills'), config: tt('tab.config'), tree: tt('tab.tree') };
  const minionOutput = mainMinion(value?.after) ? value?.after : value?.before;
  const headlines = value ? headlineDeltas(value.stats, headlineDpsStat(minionOutput)) : [];
  const minion = mainMinion(minionOutput);
  const [minionName] = useLocalizedNames(minion ? [{ kind: 'monster', id: minion.monster_variety_id, name: minion.name }] : [], lang);
  return <section className="compare-panel" aria-labelledby="compare-heading">
    <PageHeader id="compare-heading" title={tt('compare.title')} description={tt(readOnly ? 'compare.readOnly' : a && b && a !== b ? 'compare.editable' : 'compare.hint')}>
      {onShare && session.hasBuildContent && <Button variant="outline" onClick={onShare}><Share2 />{tt('overview.shareStage')}</Button>}
    </PageHeader>
    <Tabs className="cmp-root" value={activeTab} onValueChange={next => setTab(next as CompareTab)}>
      <div className="cmp-bar">
        {stagePickers}
      </div>
      <div className="cmp-context">
        <div className="cmp-identities">{([['A', a], ['B', b]] as const).map(([side, entry]) => {
          if (!entry) return null;
          const role = entry === baseline ? tt('compare.snapshot')
            : readOnly || a === b ? tt('compare.stageRole') : tt(side === 'A' ? 'compare.target' : 'compare.candidate');
          return <small key={side}><strong>{side} · {role}</strong> · {identity(entry)}</small>;
        })}</div>
        <div className="cmp-config-basis">
          <label>{tt('compare.basis')}
            <AppSelectControl aria-label={tt('compare.basis')} aria-describedby="compare-basis-scope" value={basis} onChange={event => setBasis(event.target.value as ConfigBasis)}>
              <option value="own">{tt('compare.own')}</option><option value="a">{tt('compare.useA')}</option>
            </AppSelectControl>
          </label>
          <small id="compare-basis-scope">{tt('compare.basisScope')}</small>
        </div>
        {a && b && <p className="cmp-note">{tt('compare.direction')}</p>}
        {a && b && !unsupportedTree && <div className="cmp-summary" role="status">
          {loading ? <span>{tt('compare.calculating')}</span> : <>
            {headlines.map(line => <span className="cmp-headline" key={line.id} data-tone={line.tone}>{statDefs.get(line.id)?.label ?? statNameLabel(lang, line.id)} <b>{signedPercent(line.percent)}</b></span>)}
            <span className="cmp-sentence">{summaryLine(lang, counts)}</span></>}
        </div>}
        {minion && <p className="cmp-note">{minionDpsNote(lang, minionName ?? minion.name, minionOutput?.stats.find(stat => stat.id === 'ActiveMinionLimit')?.value)}</p>}
        {a && b && !unsupportedTree && <>
          <TabsList className="cmp-tablist segmented" aria-label={tt('compare.sections')}>
            {COMPARE_TABS.map(id => <TabsTab key={id} value={id} className="cmp-tab">
              {tabLabel[id]}<span className="cmp-count" data-zero={counts[id] === 0 || (id === 'stats' && !value) || undefined}>{id === 'stats' && !value ? '…' : id === 'tree' && treeChanges === null ? '≠' : counts[id]}</span>
            </TabsTab>)}
          </TabsList>
        </>}
      </div>
      {unsupportedTree ? <p role="alert" className="cmp-note cmp-warn">{tt('build.unsupportedTreeVersion')}</p> : a && b ? <>
        {(Object.keys(a.drafts).length > 0 || Object.keys(b.drafts).length > 0) && <p className="cmp-note">{tt('compare.draftHint')}</p>}
        {drafts && <p role="note" className="cmp-note cmp-warn">{tt('compare.drafts')}</p>}
        {message && <p role="status" className="cmp-note cmp-message">{message}</p>}
        {current?.error && <p role="alert" className="cmp-note cmp-warn">{current.error}</p>}

        <TabsPanel value="stats" className="cmp-panel">
          {value && <article className="compare-summary cmp-stats">
            <h3 className="sr-only">{tt('compare.summary')}</h3>
            <div className="cmp-toolbar">
              <div className="cmp-toggles">
                <label className="cmp-toggle"><AppInput type="checkbox" checked={changedOnly} onChange={event => setChangedOnly(event.target.checked)} /> {tt('compare.changed')}</label>
                <label className="cmp-toggle"><AppInput type="checkbox" checked={unrounded} onChange={event => setUnrounded(event.target.checked)} /> {tt('compare.showPrecision')}</label>
              </div>
              <p className="cmp-note">{tt('compare.precisionHint')} {tt('compare.percentHint')}</p>
            </div>
            {!(changedOnly && counts.stats === 0) && <div className="compare-table-wrap" data-unrounded={unrounded || undefined}><table><thead><tr><th scope="col">{tt('compare.summary')}</th><th scope="col">{tt('compare.before')}</th><th scope="col">{tt('compare.after')}</th><th scope="col">{tt('compare.delta')}</th><th scope="col">{tt('compare.percent')}</th></tr></thead>
            {sections.list.map(section => {
              const rows = section.rows.map(def => ({ def, row: comparedStats.get(def.id) }))
                // Stats outside the preferred sections appear only when they carry a value.
                .filter(({ def, row }) => row && (!changedOnly || row.changed)
                  && (row.changed || !sections.appended.has(def.id) || [row.before, row.after].some(number => typeof number === 'number' && number !== 0)));
              if (!rows.length) return null;
              return <tbody key={section.rows[0].id}><tr className="cmp-section-row"><th scope="rowgroup" colSpan={5}>{section.title}</th></tr>{rows.map(({ def, row: maybe }) => {
                const row = maybe!;
                const tone = deltaTone(row.id, row.delta);
                const format = statFormat(row.id);
                const delta = comparisonDelta(row.delta, format, lang, unrounded);
                return <tr key={row.id} data-stat={row.id}>
                  <th scope="row">{def.label}</th>{[row.before, row.after].map((number, i) => <td key={i} data-label={i === 0 ? 'A' : 'B'}>{typeof number === 'number' && Number.isFinite(number) ? formatComparisonValue(number, format, lang, unrounded) : number === Infinity ? '∞' : number === -Infinity ? '−∞' : <span role="img" aria-label={tt('compare.unavailable')}>—</span>}</td>)}
                  <td className="cmp-delta" data-tone={tone} data-label={tt(isPercentageStat(format) ? 'compare.points' : 'compare.delta')} aria-label={isPercentageStat(format) ? `${tt('compare.points')}${colon(lang)}${delta}` : undefined}>{delta}</td>
                  <td className="cmp-delta" data-tone={tone} data-label={tt('compare.percent')}>{row.percent === null ? '—' : `${formatSignedNumber(row.percent, 1, 1)}%`}</td>
                </tr>;
              })}</tbody>;
            })}</table></div>}
            {changedOnly && counts.stats === 0 && <p className="cmp-none">{tt('compare.none')}</p>}
            <p className="cmp-note">{session.dataVersion ? tt('compare.basisHint').replace('{value}', session.dataVersion) : tt('compare.basisHint').replace(/\s*[(（]\{value\}[)）]/, '')}</p>
            <details className="cmp-details" open={[value.before, value.after].some(output => output.unsupported_modifiers.length || output.item_errors.length)}><summary className="disclosure" data-disclosure-level="group">{tt('compare.diagnostics')}</summary>{[value.before, value.after].map((output, index) => <div key={index}>
              <strong>{index === 0 ? 'A' : 'B'} · {tt('sidebar.mainSkill')}{colon(lang)}{output.main_skill ? skillDisplayName(output.main_skill.skill_id, lang, catalog) : absent}</strong>
              <UnincludedModifiers lines={output.unsupported_modifiers} lang={lang} /><ul>{output.item_errors.map((error, i) => <li key={i}>{slotLabel(lang, error.slot)}{colon(lang)}{error.message}</li>)}</ul>
            </div>)}</details>
          </article>}
        </TabsPanel>

        <TabsPanel value="items" className="cmp-panel">
          <h3 className="sr-only">{tt('tab.items')}</h3>
          {itemChanges.map(row => textRow(`${row.section}:${row.slot}`, slotLabel(lang, row.slot), row.before, row.after, { kind: 'item', section: row.section, slot: row.slot }))}
          {weaponChanges.map(row => textRow(`weapon:${row.set}:${row.slot}`, `${tt('compare.weaponSet')} ${row.set} · ${slotLabel(lang, row.slot)}`, row.before, row.after, { kind: 'weapon', set: row.set, slot: row.slot }))}
          {!counts.items && <p className="cmp-none">{tt('compare.none')}</p>}
        </TabsPanel>

        <TabsPanel value="skills" className="cmp-panel">
          <h3 className="sr-only">{tt('tab.skills')}</h3>
          {skillChanges.map(row => {
            const title = `${tt('compare.group')} ${row.index + 1}`;
            return <article className="compare-difference" key={row.index}>
              <header><h4>{title}</h4>{row.before?.source || row.after?.source ? <p>{tt('compare.granted')}</p> : (JSON.stringify(row.before) !== JSON.stringify(row.after) || row.mainB) && applyButton({ kind: 'skill', index: row.index }, title)}</header>
              <div className="compare-pair"><div><strong>A</strong>{skill(row.before, row.mainA, row.after)}</div><div><strong>B</strong>{skill(row.after, row.mainB, row.before)}</div></div>
            </article>;
          })}
          {!counts.skills && <p className="cmp-none">{tt('compare.none')}</p>}
        </TabsPanel>

        <TabsPanel value="config" className="cmp-panel">
          <h3 className="sr-only">{tt('compare.config')}</h3>
          <ConfigComparison rows={configChanges} lang={lang} applyButton={applyButton} />
          {!counts.config && <p className="cmp-none">{tt('compare.none')}</p>}
        </TabsPanel>

        <TabsPanel value="tree" className="cmp-panel">
          <TreeComparison a={a.saved.state} b={b.saved.state} before={value?.before} after={value?.after}
            dataVersion={session.dataVersion} meta={session.treeMeta} lang={lang} />
        </TabsPanel>
      </> : <div className="cmp-empty"><p>{tt(defaults.b ? 'compare.chooseB' : 'compare.noBaseline')}</p><p>{tt('compare.needStages')}</p>
        <div className="cmp-empty-actions">
          <Button onClick={session.saveComparisonBaseline} disabled={session.busy}>{tt('compare.saveBaseline')}</Button>
          <Button variant="outline" onClick={() => goTo('build')}>{tt('compare.openLibrary')}</Button>
        </div></div>}
    </Tabs>
  </section>;
}
