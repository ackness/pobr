import { DisclosureChevron } from '../shared/DisclosureChevron';
import { useAppDialogs } from '../shared/AppDialogs';
import { useSessionAction } from '../shared/useSessionAction';
import { useGrantedSourceLabels } from '../../hooks/useGrantedSourceLabels';
import { buildEventNote } from '../../lib/buildEvent';
import { classDisplayName } from '../../lib/nativeDisplayNames';
import { AppTooltip, AppButton, AppInput } from '../shared/controls';
import { NamedSets } from '../shared/NamedSets';
import { WeaponSetControl } from '../shared/WeaponSetControl';
import {
  formatWeaponSetRestriction,
  groupEnabledInSet,
  groupEnabledSets,
  hasThirdWeaponSet,
  isWeaponSetRestricted,
  type WeaponSetNumber,
} from '../../lib/weaponSets';
import { PageHeader } from '../shared/PageHeader';
import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { getBackend } from '../../api/backend';
import type { GemCatalogEntry, GemInput, SocketGroupInput } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { bindT, type Lang } from '../../lib/i18n';
import { GemPicker, type SupportCompareConfig } from './GemPicker';
import { GemNameCopy } from './GemNameCopy';
import { skillDisplayName } from '../../lib/skillNames';
import { activeSkillEffects, removeSkillGem, withGemCorrupted, withGemEnabled } from '../../lib/skillSelection';
export { prettySkillId } from '../../lib/skillNames';
import { GemOptimizer } from './GemOptimizer';
import { NoteEditor } from '../shared/NoteEditor';
import { AppSelect } from '../shared/AppSelect';
import { loadTradeCatalog, type TradeGem } from '../../lib/tradeOptimizer';
import { compatibleSupportAdds, skillSupportCatalog, supportPickerStatus } from '../../lib/supportOptimizer';
import { appendSupportGem, compareSupportCandidates } from '../../lib/supportComparison';
import { supportText } from '../../lib/supportI18n';
import { MinionSelection } from './MinionSelection';
import { SkillFormControls } from './SkillFormControls';
import { barShare, groupDps, topDps, type GroupDps } from '../../app/pages/skills/dps';
import { useSkillMetrics } from '../../app/pages/skills/useSkillMetrics';
import { formatStatValue } from '../../lib/statDisplay';
import { headlineDpsStat, mainMinion } from '../../lib/mainMinion';
import './skills.css';
import { useSpiritReservations } from '../../app/pages/skills/useSpiritReservations';
import { useConsumedRequest } from '../../hooks/useConsumedRequest';
import { EnergyTriggerNote } from '../config/EnergyTriggerNote';
import { resolveSkillIcon, useArtManifest } from '../../lib/artAtlas';
import { ArtSprite } from '../shared/ArtSprite';

interface Props {
  session: BuildSession;
  lang: Lang;
  active: boolean;
  focusSpirit?: number;
  onFullDps?: () => void;
  focusOptimizer?: { group: number; nonce: number };
}

type SkillGem = SocketGroupInput['gems'][number];

export function SkillsPanel({ session, lang, active, focusOptimizer, focusSpirit, onFullDps }: Props) {
  const tt = bindT(lang);
  const [entries, setEntries] = useState<GemCatalogEntry[]>([]);
  const [trade, setTrade] = useState<TradeGem[]>();
  const [catalogError, setCatalogError] = useState(false);
  const [showAllGroups, setShowAllGroups] = useState(false);
  useEffect(() => {
    let active = true;
    getBackend().then(backend => backend.gemCatalog())
      .then(gems => {
        if (!active) return;
        if (gems.length) setEntries(gems);
        else setCatalogError(true);
      })
      .catch(() => { if (active) setCatalogError(true); });
    loadTradeCatalog().then(loaded => { if (active) setTrade(loaded.gems ?? []); })
      .catch(() => { if (active) setTrade([]); });
    return () => { active = false; };
  }, []);

  const supportCatalog = useMemo(() => skillSupportCatalog(entries, trade ?? []), [entries, trade]);
  const supportById = useMemo(() => new Map(supportCatalog.map(gem => [gem.skill_id, gem])), [supportCatalog]);
  const catalog = useMemo(() => entries.map(entry => ({
    ...entry, is_lineage: supportById.get(entry.skill_id)!.is_lineage === true,
  })), [entries, supportById]);
  const byId = useMemo(() => new Map(catalog.map((e) => [e.skill_id, e])), [catalog]);
  const actives = useMemo(() => catalog.filter((e) => !e.is_support), [catalog]);
  const supports = useMemo(() => catalog.filter((e) => e.is_support), [catalog]);
  const gemName = (skillId: string) => skillDisplayName(skillId, lang, byId);
  const gemLabel = (gem: SocketGroupInput['gems'][number]) => gem.skill_id ? skillDisplayName(gem.skill_id, lang, byId, gem.name_spec ?? undefined)
    : gem.name_spec ? `${gem.name_spec} · ${tt('skills.unresolved')}` : tt('skills.unresolved');

  const groups = session.socketGroups;
  const loadingCatalog = !catalogError && !catalog.length;
  const waitingForNames = lang !== 'en-US' && loadingCatalog && groups.length > 0;
  const [spiritRequested, setSpiritRequested] = useState(0);
  const spiritReport = useSpiritReservations(session, active && (spiritRequested > 0 || focusSpirit !== undefined), spiritRequested);
  const spiritSummary = useRef<HTMLDivElement>(null);
  const spiritFocusRequest = useConsumedRequest(active, focusSpirit, () => {
    setShowAllGroups(true);
    spiritSummary.current?.scrollIntoView({ block: 'start', behavior: 'smooth' });
    spiritSummary.current?.focus();
  });
  useEffect(spiritFocusRequest, [spiritFocusRequest]);
  const sourceLabels = useGrantedSourceLabels(session, lang);
  const mainIndex = session.calcParams.main_socket_group;
  // Retain only the selected workspace; group ordinals cannot own it after compaction.
  const [openGroup, setOpenGroup] = useState<{ index: number; revision: number; focusNonce?: number } | null>(null);
  const storedIdx = openGroup?.revision === session.socketGroupRevision ? openGroup.index : null;
  // The master-detail always has a group selected: the one the player chose, else the main skill.
  const defaultIdx = mainIndex !== undefined && groups[mainIndex] ? mainIndex : groups.length ? 0 : null;
  const openIdx = storedIdx !== null && groups[storedIdx] ? storedIdx : defaultIdx;
  const setOpenIdx = (index: number | null, focusNonce?: number) => setOpenGroup(index === null
    ? null : { index, revision: session.socketGroupRevision, focusNonce });
  const optimizerFocusRequest = useConsumedRequest(active, focusOptimizer?.nonce, () => {
    if (focusOptimizer && groups[focusOptimizer.group]) setOpenIdx(focusOptimizer.group, focusOptimizer.nonce);
  });
  useLayoutEffect(optimizerFocusRequest, [optimizerFocusRequest]);
  const consumeOptimizerFocus = useCallback((nonce: number) => {
    setOpenGroup(group => group?.focusNonce === nonce ? { ...group, focusNonce: undefined } : group);
  }, []);
  useLayoutEffect(() => {
    if (openGroup && storedIdx === null) setOpenGroup(null);
  }, [session.socketGroupRevision, storedIdx]);

  const pickerGroup = openIdx === null ? undefined : groups[openIdx];
  const supportPickerKey = useMemo(() => JSON.stringify([session.socketGroupRevision, session.dataVersion, session.treeVersion,
    openIdx, groups, session.character?.level]),
  [session.socketGroupRevision, session.dataVersion, session.treeVersion, openIdx, groups, session.character?.level]);
  const [compatibleSupports, setCompatibleSupports] = useState<{ key: string; catalog: typeof supportById; gems?: Map<string, GemInput> }>();
  const artManifest = useArtManifest();
  const pickerResult = compatibleSupports?.key === supportPickerKey && compatibleSupports.catalog === supportById
    ? compatibleSupports : undefined;
  const characterLevel = session.character?.level ?? 1;
  useLayoutEffect(() => {
    if (!active || !pickerGroup || openIdx === null || !trade || !entries.length || pickerResult?.gems) return;
    const controller = new AbortController();
    compatibleSupportAdds(groups, openIdx, supportById, characterLevel, controller.signal)
      .then(gems => {
        if (!controller.signal.aborted) setCompatibleSupports({ key: supportPickerKey, catalog: supportById, gems });
      })
      .catch(() => {
        if (!controller.signal.aborted) setCompatibleSupports({ key: supportPickerKey, catalog: supportById });
      });
    return () => controller.abort();
  }, [active, supportPickerKey, supportById, trade]);

  const availableSupports = useMemo(() => supports.filter(gem => pickerResult?.gems?.has(gem.skill_id)), [supports, pickerResult]);
  const optimizerSkillKeys = useMemo(() => groups.map(group => JSON.stringify(group.gems
    .filter(gem => !supportById.get(gem.skill_id)?.is_support).map(gem => gem.skill_id).sort())), [groups, supportById]);

  const updateGroup = (idx: number, patch: Partial<SocketGroupInput>) => {
    session.setSocketGroups(groups.map((g, i) => (i === idx ? { ...g, ...patch } : g)));
  };
  const updateGem = (idx: number, gemIdx: number, patch: Partial<SkillGem> | ((gem: SkillGem) => SkillGem)) => {
    updateGroup(idx, { gems: groups[idx].gems.map((gem, index) => index !== gemIdx ? gem
      : typeof patch === 'function' ? patch(gem) : { ...gem, ...patch }) });
  };

  // What each group's selected skill deals on its own, for the bars beside the list.
  const dpsSnapshot = useSkillMetrics(session, active);
  // The calculated summoning skill's damage is its main minion's.
  const mainSkill = session.calc?.main_skill, minion = mainMinion(session.calc);
  const damageStat = headlineDpsStat(session.calc);
  const activeWeaponSet = session.activeWeaponSet ?? 1;
  const hasThird = hasThirdWeaponSet(session);
  const weaponSetLabel = `${tt('weapons.set')} ${activeWeaponSet}`;
  const metricLabel = tt(minion ? 'sidebar.minionHitDps' : 'sidebar.combinedDps');
  const calculatedMinion = mainSkill && minion ? { group_index: mainSkill.group_index, active_skill_index: mainSkill.active_skill_index, dps: minion.dps } : null;
  const dpsRows = useMemo(() => dpsSnapshot?.revision === session.socketGroupRevision
    ? groupDps(dpsSnapshot.skills, groups, calculatedMinion, id => !!byId.get(id)?.tags.includes('CreatesMinion')) : new Map<number, GroupDps>(),
  // eslint-disable-next-line react-hooks/exhaustive-deps -- the minion is compared by value.
  [dpsSnapshot, session.socketGroupRevision, groups, byId, calculatedMinion?.group_index, calculatedMinion?.active_skill_index, calculatedMinion?.dps]);
  const dpsTop = topDps(dpsRows);

  const toolbar = active && <div className="skills-toolbar">
    <GemPicker
      entries={actives}
      placeholder={tt('skills.addPlaceholder')}
      disabled={session.busy || catalog.length === 0}
      lang={lang}
      onPick={(skillId) => {
        session.setSocketGroups([
          ...groups,
          { enabled: true, gems: [{ skill_id: skillId, level: 20, quality: 0 }] },
        ]);
        setOpenIdx(groups.length);
      }}
    />
    {groups.length > 0 && <p className="skill-list-note">{tt('skills.individualDpsHint')}</p>}
  </div>;

  const groupViews = groups.map((group, idx) => {
    const isMain = idx === mainIndex;
    const isOpen = idx === openIdx;
    const effects = activeSkillEffects(group, byId);
    const selectedEffect = effects[(group.main_active_skill ?? 1) - 1];
    const selectedId = selectedEffect?.skillId;
    const disabledActive = group.gems.some(gem => gem.enabled === false && (byId.get(gem.skill_id)?.active_effect_ids.length ?? 0) > 0);
    const unresolvedGem = group.gems.some(gem => !byId.has(gem.skill_id));
    const noActiveTitle = disabledActive ? 'skills.disabledActive' : unresolvedGem ? 'skills.unrecognisedActive' : 'skills.missingActive';
    const noActiveHint = disabledActive ? 'skills.disabledActiveHint' : unresolvedGem ? 'skills.unrecognisedActiveHint' : 'skills.missingActiveHint';
    const groupTitle = selectedId ? gemName(selectedId) : tt(noActiveTitle);
    const activeGem = selectedEffect ? group.gems[selectedEffect.gemIndex] : undefined;
    const activeMeta = selectedId ? byId.get(selectedId) ?? (activeGem ? byId.get(activeGem.skill_id) : undefined) : undefined;
    const groupIconFrame = resolveSkillIcon(artManifest, selectedId ?? activeGem?.skill_id, {
      isSupport: activeMeta?.is_support,
      gemId: activeGem?.skill_id,
    });
    const supportGems = group.gems.filter(gem => gem !== activeGem);
    const pickerState = supportPickerStatus(group, supportCatalog, isOpen ? pickerResult?.gems?.size : undefined,
      catalogError || Boolean(pickerResult && !pickerResult.gems));
    const trigger = group.gems.find(gem => gem.enabled !== false && byId.get(gem.skill_id)?.tags.includes('Meta'));
    const optimizerSkillKey = optimizerSkillKeys[idx];
    const dps = dpsRows.get(idx);
    const eventNote = dps?.kind === 'event' ? buildEventNote(dps.event, lang) : undefined;
    const source = sourceLabels[idx];
    const spirit = spiritReport?.groups.get(idx);
    // Loading the catalog can change the optimizer's skill key. Focus the settled instance.
    const focusNonce = storedIdx === idx && (catalog.length > 0 || catalogError) ? openGroup?.focusNonce : undefined;
    const optimizer = isOpen && (
      <GemOptimizer
        key={`${session.socketGroupRevision}:${optimizerSkillKey}`}
        skillKey={optimizerSkillKey}
        session={session}
        lang={lang}
        active={active}
        groupIndex={idx}
        catalog={supportCatalog}
        gemCatalog={byId}
        gemName={gemName}
        focusNonce={focusNonce}
        onFocusConsumed={consumeOptimizerFocus}
      />
    );
    const availableSets: WeaponSetNumber[] = hasThird || group.weapon_set === 3 || group.weapon_set_mask?.[2] === true ? [1, 2, 3] : [1, 2];
    const hasThreeForGroup = availableSets.length === 3;
    const enabledSets = groupEnabledSets(group, hasThreeForGroup);
    const boundInactive = !groupEnabledInSet(group, activeWeaponSet);
    const calculatedMainIdx = mainSkill?.group_index;
    const isTargetMain = idx === (mainIndex ?? calculatedMainIdx);
    const unavailableReason = !group.enabled || (boundInactive && enabledSets.length === 0)
      ? tt('picker.compareDisabled')
      : boundInactive
        ? tt('picker.compareInactiveWeaponSet').replace('{weaponSet}', `${tt('weapons.set')} ${enabledSets.join(' / ')}`)
        : !isTargetMain
          ? tt('picker.compareNotMain')
          : session.calcError || calculatedMainIdx !== idx
            ? tt('picker.compareNoBaseline')
            : undefined;
    const compareContextKey = JSON.stringify([
      session.stateVersion,
      session.socketGroupRevision,
      session.dataVersion,
      session.treeVersion,
      activeWeaponSet,
      idx,
      calculatedMainIdx ?? null,
      mainSkill?.active_skill_index ?? null,
      damageStat,
    ]);
    const minionInfo = minion
      ? {
          name: minion.name || tt('minion.title'),
          varietyId: minion.monster_variety_id,
          limit: session.calc?.stats?.find(stat => stat.id === 'ActiveMinionLimit')?.value ?? undefined,
        }
      : undefined;
    const supportCompare: SupportCompareConfig = {
      contextKey: compareContextKey,
      canCompare: !unavailableReason,
      unavailableReason,
      skillName: groupTitle,
      metricLabel,
      minion: minionInfo,
      weaponSetLabel,
      damageStat,
      evaluateSlice: async (skillIds, baseline, signal) => {
        const request = session.currentRequest();
        if (!request || !pickerResult?.gems) throw new Error(tt('picker.compareNoBaseline'));
        return compareSupportCandidates({
          request,
          groupIndex: idx,
          skillIds,
          candidateGems: pickerResult.gems,
          damageStat,
          baseline,
          signal,
        });
      },
    };
    const supportPicker = active && isOpen && (
      <div className="skill-group-picker">
        <p className="skills-hint" role="status">{pickerState.status !== 'full' && `${tt('skills.remainingSupports').replace('{count}', String(pickerState.remaining))} `}{tt(`skills.supportPicker.${pickerState.status}`)}</p>
        {pickerState.partial && pickerState.status !== 'unknown' && <p className="skills-hint">{tt('skills.supportPartial')}</p>}
        {pickerState.status !== 'full' && <GemPicker
          entries={availableSupports}
          placeholder={tt('skills.addSupport')}
          disabled={session.busy || ['loading', 'error', 'unknown'].includes(pickerState.status)}
          lang={lang}
          supportCompare={supportCompare}
          onPick={(skillId) => {
            const gem = pickerResult?.gems?.get(skillId);
            if (gem) updateGroup(idx, { gems: appendSupportGem(group, gem).gems });
          }}
        />}
      </div>
    );
    const note = active && isOpen && (
      <div className="skill-group-note">
        <NoteEditor
          value={session.annotations[`skill:${idx}`] ?? ''}
          onCommit={(text) => session.setAnnotation(`skill:${idx}`, text)}
          lang={lang}
        />
      </div>
    );
    const weaponBadge = formatWeaponSetRestriction(group, hasThreeForGroup, tt('weapons.set'), tt('weapons.none'));
    const restricted = isWeaponSetRestricted(group, hasThreeForGroup);
    const weaponBindingValue = !restricted ? '0' : enabledSets.length === 0 ? 'none' : enabledSets.join(',');
    const multiSetOptions = hasThreeForGroup
      ? ([[1, 2], [1, 3], [2, 3]] as const).map(pair => ({
          value: pair.join(','),
          label: `${tt('weapons.set')} ${pair.join(' / ')}`,
        }))
      : [];
    const weaponBinding = (
      <div className="skill-weapon-binding"><label>{tt('weapons.binding')}</label>
        <AppSelect ariaLabel={tt('weapons.binding')} value={weaponBindingValue}
          options={[
            { value: '0', label: tt('weapons.both') },
            ...availableSets.map(set => ({ value: String(set), label: `${tt('weapons.set')} ${set}` })),
            ...multiSetOptions,
            ...(weaponBindingValue === 'none' ? [{ value: 'none', label: tt('weapons.none') }] : []),
          ]}
          disabled={session.busy} onChange={value => {
            if (value === '0') {
              updateGroup(idx, { weapon_set: null, weapon_set_mask: undefined });
            } else if (value === 'none') {
              updateGroup(idx, { weapon_set: null, weapon_set_mask: [false, false, false] });
            } else if (value === '1' || value === '2' || value === '3') {
              updateGroup(idx, { weapon_set: Number(value) as WeaponSetNumber, weapon_set_mask: undefined });
            } else {
              const picked = new Set(value.split(',').map(Number));
              updateGroup(idx, { weapon_set: null, weapon_set_mask: [picked.has(1), picked.has(2), picked.has(3)] });
            }
          }} />
      </div>
    );
    const fullDps = (
      <div className="skill-full-dps-controls">
        <label><AppInput type="checkbox" checked={group.include_in_full_dps ?? false} disabled={session.busy}
          onChange={event => updateGroup(idx, { include_in_full_dps: event.target.checked })} />{tt('skills.fullDps')}</label>
        <label>{tt('skills.groupCount')}<AppInput type="number" min={0} step="any" aria-label={tt('skills.groupCount')}
          placeholder={tt('skills.groupCountPlaceholder')}
          value={group.group_count ?? ''} disabled={session.busy} onChange={event => {
            const value = event.target.value;
            if (!value || Number.isFinite(Number(value)) && Number(value) >= 0) updateGroup(idx, { group_count: value ? Number(value) : null });
          }} /></label>
        <p className="skills-hint">{tt('skills.fullDpsHint')}{onFullDps && <>{' '}<AppButton className="skill-full-dps-link" onClick={onFullDps}>{tt('skills.viewFullDps')}</AppButton></>}</p>
      </div>
    );
    const effectControl = effects.length > 1 && <label className="skill-effect-control">{tt('skills.effect')}
      <AppSelect ariaLabel={tt('skills.effect')} value={String(group.main_active_skill ?? 1)} disabled={session.busy}
        options={effects.map((effect, index) => ({ value: String(index + 1), label: `${index + 1} · ${gemName(effect.skillId)}` }))}
        onChange={value => updateGroup(idx, { main_active_skill: Number(value) })} />
    </label>;
    const gemList = (
      <ul className="skill-gems">
        {group.gems.map((gem, gemIdx) => {
          const meta = byId.get(gem.skill_id);
          const gemIconFrame = resolveSkillIcon(artManifest, gem.skill_id, { isSupport: meta?.is_support });
          return <li key={gemIdx} className={`skill-gem${gem === activeGem ? ' is-active' : ''}${gem.enabled === false ? ' is-disabled' : ''}`}
            data-gem-kind={meta?.is_support === true ? 'support' : meta?.is_support === false ? 'active' : undefined}
            data-colour={meta?.colour ?? undefined}>
            <AppTooltip content={gem.skill_id === '' ? tt('skills.unresolvedHint') : undefined}><span className={`gem-name${gemIconFrame ? ' has-art' : ''}`} tabIndex={gem.skill_id === '' ? 0 : undefined}>
              {gemIconFrame && (
                <span className={`gem-icon-badge${meta?.is_support ? ' is-support' : ' is-active'}`} aria-hidden="true">
                  <ArtSprite manifest={artManifest} frame={gemIconFrame} lazy />
                </span>
              )}
              {meta?.colour && ['str', 'dex', 'int'].includes(meta.colour) && <span className="sr-only">{tt(`tree.attr.${meta.colour}`)} · </span>}
              {gemLabel(gem)}
              {meta && <small className="gem-kind-label">{tt(meta.is_support ? 'compare.support' : 'compare.active')}</small>}
              {meta?.is_lineage && <span className="gem-lineage-badge">{tt('picker.lineage')}</span>}
              <GemNameCopy skillId={gem.skill_id} name={gemName(gem.skill_id)} lang={lang} />
            </span></AppTooltip>
            <span className="gem-controls">
              <label className="gem-enabled"><AppInput type="checkbox" aria-label={tt('skills.gemEnabled')}
                checked={gem.enabled !== false} disabled={session.busy}
                onChange={event => updateGroup(idx, withGemEnabled(group, gemIdx, event.target.checked, byId))} />{tt('skills.gemEnabled')}</label>
              {meta?.is_support && (supportById.get(gem.skill_id)?.max_level ?? 1) === 1
                ? <span className="gem-number gem-level">{tt('skills.level')}<span aria-label={tt('skills.notApplicable')}>—</span></span>
                : <label className="gem-number gem-level">{tt('skills.level')}<AppInput
                    type="number"
                    min={1}
                    max={40}
                    value={gem.level}
                    disabled={session.busy}
                    aria-label={tt('skills.level')}
                    onChange={(e) => {
                      const level = Number(e.target.value);
                      if (!Number.isInteger(level) || level < 1) return;
                      updateGem(idx, gemIdx, { level });
                    }}
                  /></label>}
              {meta?.is_support
                ? <span className="gem-number gem-quality">{tt('skills.quality')}<span aria-label={tt('skills.notApplicable')}>—</span></span>
                : <label className="gem-number gem-quality">{tt('skills.quality')}<AppInput
                    type="number"
                    min={0}
                    max={23}
                    value={gem.quality}
                    disabled={session.busy}
                    aria-label={tt('skills.quality')}
                    onChange={(e) => {
                      const quality = Number(e.target.value);
                      if (!Number.isInteger(quality) || quality < 0) return;
                      updateGem(idx, gemIdx, { quality });
                    }}
                  /></label>}
              <AppButton
                className="skill-remove"
                disabled={session.busy || catalog.length === 0}
                title={tt('skills.removeGem')}
                aria-label={tt('skills.removeGem')}
                onClick={() => updateGroup(idx, removeSkillGem(group, gemIdx, byId))}
              >
                ×
              </AppButton>
            </span>
            <details className="gem-advanced"><summary className="disclosure">{tt('skills.gemAdvanced')}</summary>
              <div className="gem-advanced-controls">
              <label className="gem-count">{tt('skills.count')}<AppInput type="number" min={0} step="any" value={gem.count ?? 1}
                aria-label={tt('skills.gemCount')} disabled={session.busy} onChange={event => {
                  const count = Number(event.target.value);
                  if (Number.isFinite(count) && count >= 0) updateGem(idx, gemIdx, { count });
                }} /></label>
              <AppTooltip content={tt('skills.corruptedHint')}><label className="gem-corrupted">
                {tt('skills.corrupted')}
                <AppInput
                  type="checkbox"
                  checked={gem.corrupted === true}
                  disabled={session.busy}
                  aria-label={tt('skills.corrupted')}
                  onChange={(e) => updateGem(idx, gemIdx, gem => withGemCorrupted(gem, e.target.checked))}
                />
              </label></AppTooltip>
              </div>
            </details>
          </li>;
        })}
      </ul>
    );
    const minionControls = group.gems.map((gem, gemIndex) => <MinionSelection key={gemIndex} session={session} lang={lang}
      groupIndex={idx} gemIndex={gemIndex} gemName={gemLabel(gem)} />);
    return { header: (
      <div
        key={idx}
        data-spirit-reserving={spirit?.reserves || undefined}
        className={`skill-group${isMain ? ' is-main' : ''}${group.enabled ? '' : ' is-disabled'}${isOpen ? ' is-selected' : ''}`}
      >
        <div className="skill-group-header">
          <AppButton
            className={`skill-main-toggle${isMain ? ' is-on' : ''}`}
            aria-pressed={isMain}
            disabled={session.busy}
            title={tt('skills.setMain')}
            aria-label={tt('skills.setMain')}
            onClick={() => session.updateParams({ main_socket_group: idx })}
          >
            ★
          </AppButton>
          <AppButton
            className="skill-group-title disclosure" data-disclosure-level="group"
            aria-expanded={isOpen}
            onClick={() => setOpenIdx(idx)}
          >
            <DisclosureChevron className="row-caret" />
            <span className="skill-group-name">
              {groupIconFrame && (
                <span className="skill-group-icon" data-colour={activeMeta?.colour ?? undefined} aria-hidden="true">
                  <ArtSprite manifest={artManifest} frame={groupIconFrame} lazy />
                </span>
              )}
              {groupTitle}
              {Boolean(session.annotations[`skill:${idx}`]?.trim()) && (
                <span className="note-dot" aria-hidden />
              )}
            </span>
            {weaponBadge && <span className="ui-badge">{weaponBadge}</span>}
                  {spirit?.reserves && <span className="skill-spirit-cost">
                    {spiritReport!.shared.some(entry => entry.groups.includes(idx)) ? tt('skills.spiritShared')
                      : tt('skills.spiritReserving')}
                    {(spirit.released > 0) && ` · ${tt('skills.spiritReleased').replace('{value}', formatStatValue(spirit.released, 'int', lang))}`}
                  </span>}
            {isMain && <span className="skill-group-main">{tt('skills.main')}</span>}
            {group.include_in_full_dps && <span className="ui-badge">{tt('skills.inFullDps')}</span>}
            {source && (
              <span className="granted-badge" title={group.source?.match(/^Item:[^:]*:(.+)$/)?.[1]}>
                {source}
              </span>
            )}
          </AppButton>
          {supportGems.length > 0 && (
            <span className="skill-group-supports">
              {/* Lines break only between gems: a name never splits, and each "·" stays with the name before it. */}
              {supportGems.map((g, i) => <Fragment key={i}>
                {i > 0 && ' '}
                <span className="skill-group-support">
                  {gemLabel(g)}{byId.get(g.skill_id)?.is_lineage ? ` [${tt('picker.lineage')}]` : ''}{i < supportGems.length - 1 && ' ·'}
                </span>
              </Fragment>)}
            </span>
          )}
          <span className="skill-dps-value" data-kind={dps?.kind ?? 'unavailable'} title={dps?.kind === 'minion' ? tt('skills.minionDps') : dps?.kind === 'summoner' ? tt('skills.summonerPending') : eventNote}>
            {dps?.kind === 'damage' ? <>{formatStatValue(dps.dps, 'float2', lang)}<span className="sr-only"> DPS</span></>
              : dps?.kind === 'minion' ? <>{formatStatValue(dps.dps, 'float2', lang)}<span className="sr-only"> {tt('skills.minionDps')}</span></>
              : dps?.kind === 'summoner' ? <span className="sr-only">{tt('skills.summonerPending')}</span>
              : eventNote ? <span className="sr-only">{eventNote}</span>
              : dps?.kind === 'none' ? <span className="sr-only">{tt('skills.noDamageA11y')}</span> : null}
          </span>
          <span className="skill-dps-bar" aria-hidden="true">
            {(dps?.kind === 'damage' || dps?.kind === 'minion') && <span style={{ width: `${barShare(dps.dps, dpsTop) * 100}%` }} />}
          </span>
          <label className="skill-group-toggle">
            <AppInput
              type="checkbox"
              checked={group.enabled}
              disabled={session.busy}
              onChange={(e) => updateGroup(idx, { enabled: e.target.checked })}
            />
            {tt('skills.enabled')}
          </label>
          <AppButton
            className="skill-remove"
            disabled={session.busy}
            title={tt('skills.removeGroup')}
            aria-label={tt('skills.removeGroup')}
            onClick={() => {
              session.removeSocketGroup(idx);
              setOpenIdx(null);
            }}
          >
            ×
          </AppButton>
          {dps?.kind === 'damage' && <EnergyTriggerNote trigger={dps.unmodelled_meta_trigger} catalog={byId} lang={lang} className="col-start-2 -col-end-1 row-start-4 mt-2" />}
        </div>
      </div>
    ), detail: isOpen && (
      <div className="skill-detail" key={`${session.socketGroupRevision}:${idx}`}>
        <header className="skill-detail-head">
          <h3 className="skill-detail-title">
            {groupIconFrame && (
              <span className="skill-detail-icon" data-colour={activeMeta?.colour ?? undefined} aria-hidden="true">
                <ArtSprite manifest={artManifest} frame={groupIconFrame} />
              </span>
            )}
            {groupTitle}
            {selectedId && <GemNameCopy skillId={selectedId} name={gemName(selectedId)} lang={lang} />}</h3>
          {trigger && activeGem !== trigger && <p className="skills-hint">{tt('skills.triggeredBy').replace('{skill}', gemLabel(trigger))}</p>}
          <div className="skill-detail-tags">
            {isMain && <span className="skill-detail-tag">{tt('skills.main')}</span>}
            {source && <span className="skill-detail-tag">{source}</span>}
          </div>
          {dps?.kind === 'damage' && <div className="skill-detail-dps"><span>{tt('sidebar.combinedDps')}</span><strong>{formatStatValue(dps.dps, 'float2', lang)}</strong></div>}
          {eventNote && <p className="skills-hint">{eventNote}</p>}
          {dps?.kind === 'damage' && <EnergyTriggerNote trigger={dps.unmodelled_meta_trigger} catalog={byId} lang={lang} />}
          {dps?.kind === 'minion' && <div className="skill-detail-dps"><span>{tt('skills.minionDps')}</span><strong>{formatStatValue(dps.dps, 'float2', lang)}</strong></div>}
          {dps?.kind === 'summoner' && <p className="skill-detail-dps">{tt('skills.summonerPending')}</p>}
          {active && <div className="skill-detail-controls">
            {weaponBinding}
            {effectControl}
          </div>}
        </header>
        {!selectedId && <p className="skills-hint">{tt(noActiveHint)}</p>}
        {active && <SkillFormControls session={session} lang={lang} groupIndex={idx} catalog={byId} />}
        {active && <section className="skill-gems-section" aria-label={tt('skills.groupGems')}>
          <h4 className="skill-section-label">{tt('skills.gems')}</h4>
          <div className="gem-column-labels" aria-hidden="true">
            <span /><span>{tt('calcs.skill')}</span><span>{tt('skills.level')}</span><span>{tt('skills.quality')}</span>
            <span />
          </div>
          {gemList}
          {supportPicker}
        </section>}
        <section className="skill-support-section" aria-label={supportText(lang, 'title')}>
          {optimizer}
        </section>
        {active && <details className="skill-advanced">
          <summary className="disclosure">{tt('skills.advanced')}</summary>
          <div className="skill-advanced-body">
            {fullDps}
            {minionControls}
            {note}
          </div>
        </details>}
      </div>
    ) };
  });

  return (
    <section className="ui-page skills-page" aria-labelledby="skills-heading" hidden={!active}>
      {active && <PageHeader id="skills-heading" title={tt('skills.title')} description={tt('skills.hint')}>
        <WeaponSetControl session={session} lang={lang} />
      </PageHeader>}
      {active && <div className="skills-controls-bar">
        <NamedSets session={session} lang={lang} kind="skill" />
        {groups.length > 0 && <div ref={spiritSummary} className="skill-spirit-summary" tabIndex={-1}>
          <AppButton disabled={session.busy} onClick={() => setSpiritRequested(value => value + 1)}>{tt('skills.inspectSpirit')}</AppButton>
          {(spiritRequested > 0 || focusSpirit !== undefined) && <p role="status">{spiritReport === undefined ? tt('skills.spiritPending') : spiritReport === null ? tt('skills.spiritUnavailable') : tt('skills.spiritExplanation')}</p>}
          {spiritReport?.shared.map(entry => <p key={entry.skillId}>{tt('skills.spiritSharedGroups')
            .replace('{groups}', entry.groups.map(index => index + 1).join(tt('format.listSeparator')))
            .replace('{skill}', gemName(entry.skillId))}</p>)}
          {spiritReport?.limited && <p role="note">{tt('skills.spiritLimits')}</p>}
        </div>}
      </div>}
      {catalogError && <p className="opt-error">{supportText(lang, 'catalogError')}</p>}
      {loadingCatalog && <p className="skills-hint" role="status">{supportText(lang, 'loading')}</p>}
      {/* Keep the editors mounted during a language change, but don't flash prettified IDs in Chinese. */}
      <div className="skill-groups" hidden={waitingForNames} data-list-expanded={showAllGroups || undefined}>
        <aside className="skill-group-list">
          {groups.length > 0 ? toolbar : active && <div className="skills-empty">
            <h3>{tt('skills.firstSkillTitle')}</h3>
            <p>{tt('skills.firstSkillHint')}</p>
            {toolbar}
          </div>}
          {groupViews.map(view => view.header)}

        {groups.length > 1 && <AppButton className="skills-list-toggle" aria-expanded={showAllGroups} onClick={() => setShowAllGroups(value => !value)}>
          {showAllGroups ? tt('skills.selectedOnly') : tt('skills.allGroups', { count: groups.length })}
        </AppButton>}
        </aside>
        {groupViews.find(view => view.detail)?.detail}
      </div>
      {active && <details className="skills-advanced" open={session.library.skillSets.length > 0 || undefined}>
        <summary className="disclosure" data-disclosure-level="group">{tt('sets.title')}</summary>
        <SkillSets session={session} lang={lang} catalog={byId} />
      </details>}
    </section>
  );
}

/** Skill-group sets: save whole presets and switch in one click (sidebar updates immediately). */
export function SkillSets({ session, lang, catalog }: { session: BuildSession; lang: Lang; catalog: ReadonlyMap<string, GemCatalogEntry> }) {
  const tt = bindT(lang);
  const [name, setName] = useState('');
  const dialogs = useAppDialogs(lang);
  const captureAction = useSessionAction(session);
  return (
    <div className="skill-sets" role="group" aria-label={tt('sets.title')}>
      <span className="skill-sets-title">{tt('sets.title')}</span>
      {session.library.skillSets.map((set) => {
        const displayName = classDisplayName(session.classNames, set.name, lang);
        const confirmRemove = tt('sets.confirmRemove', { name: displayName });
        return (
          <span key={set.id} className="skill-set-chip">
            {tt('format.parenthetical', { label: displayName, detail: set.groups.length })}
            <AppButton disabled={session.busy} onClick={async () => {
              const valid = captureAction();
              const replaced = session.socketGroups.map((group, index) => {
                const effect = activeSkillEffects(group, catalog)[(group.main_active_skill ?? 1) - 1];
                const names = group.gems.map(gem => gem.skill_id ? skillDisplayName(gem.skill_id, lang, catalog) : gem.name_spec || tt('skills.unresolved'));
                const activeLabel = effect ? skillDisplayName(effect.skillId, lang, catalog) : tt(group.gems.length ? 'skills.unrecognisedActive' : 'skills.emptyGroup');
                return `${index + 1}. ${tt('format.parenthetical', { label: activeLabel, detail: names.join(' · ') })}`;
              }).join('\n');
              if (await dialogs.confirm(tt('sets.confirmApply').replace('{name}', displayName).replace('{groups}', replaced || tt('skills.emptyGroup'))) && valid() && !session.busy) session.applySkillSet(set.id);
            }}>
              {tt('sets.apply')}
            </AppButton>
            <AppButton className="skill-remove" title={tt('sets.remove')} aria-label={`${tt('sets.remove')}: ${displayName}`} data-agent-confirm={confirmRemove} onClick={async event => {
              const valid = captureAction();
              if (await dialogs.confirm(confirmRemove, tt('sets.remove'), event.currentTarget) && valid()) session.removeSkillSet(set.id);
            }}>
              ×
            </AppButton>
          </span>
        );
      })}
      <AppInput
        placeholder={tt('sets.namePlaceholder')}
        value={name}
        onChange={(e) => setName(e.target.value)}
        aria-label={tt('sets.namePlaceholder')}
      />
      <AppButton
        disabled={!name.trim() || session.socketGroups.length === 0}
        onClick={() => {
          session.saveSkillSet(name.trim());
          setName('');
        }}
      >
        {tt('sets.save')}
      </AppButton>
    </div>
  );
}
