import type { ClassNames, GemCatalogEntry, SocketGroupInput } from '../api/types';
import { AppSelectControl } from '../components/shared/controls';
import { Button } from '../components/ui/button';
import { rarityOf, useItemDisplayNames } from '../hooks/useLocalizedLines';
import { useSkillCatalog } from '../hooks/useSkillName';
import type { BuildStage, LocalBuild } from '../lib/buildWorkspace';
import { bindT, slotLabel, type Lang } from '../lib/i18n';
import { classDisplayName } from '../lib/nativeDisplayNames';
import { activeSkillEffects } from '../lib/skillSelection';
import { isSyntheticSkill, skillDisplayName } from '../lib/skillNames';
import { groupEnabledInSet } from '../lib/weaponSets';
import { stageDisplayName } from '../lib/workspaceNames';

// A support can grant an active effect; the stored ordinal is not a gem index.
function savedEffect(group: SocketGroupInput, catalog: ReadonlyMap<string, GemCatalogEntry>, lang: Lang) {
  if (!catalog.size) return undefined;
  const effect = activeSkillEffects(group, catalog)[(group.main_active_skill ?? 1) - 1];
  if (!effect) return undefined;
  // Without a catalog entry, the number of effects an earlier gem contributed is unknown.
  const unresolved = group.gems.slice(0, effect.gemIndex + 1).some(gem =>
    gem.enabled !== false && !catalog.has(gem.skill_id) && !isSyntheticSkill(gem.skill_id));
  if (unresolved) return undefined;
  return skillDisplayName(effect.skillId, lang, catalog);
}

const previewSlots = ['weapon1', 'bodyarmour', 'weapon2'];

export function BuildStagePreview({ build, stage, classNames, lang, current, busy, onBrowse, onOpen }: {
  build: LocalBuild; stage: BuildStage; classNames: ClassNames; lang: Lang; current: boolean; busy: boolean;
  onBrowse: (stageId: string) => void; onOpen: () => void;
}) {
  const tt = bindT(lang);
  const catalog = useSkillCatalog();
  const { character, items, limbs, socketGroups, params } = stage.saved.state;
  const mainIndex = params.main_socket_group;
  const main = mainIndex === undefined ? undefined : socketGroups[mainIndex];
  const mainName = main && savedEffect(main, catalog, lang);
  const names = new Set<string>();
  if (mainIndex === undefined) {
    const activeSet = stage.saved.state.weaponSwap?.active ?? 1;
    for (const group of socketGroups) {
      if (!group.enabled || !groupEnabledInSet(group, activeSet)) continue;
      const name = savedEffect(group, catalog, lang);
      if (name) names.add(name);
      if (names.size === 3) break;
    }
  }
  const equipment = [...items, ...limbs].filter(item => item.text.trim())
    .sort((a, b) => equipmentRank(a) - equipmentRank(b)).slice(0, 3);
  const itemNames = useItemDisplayNames(equipment.map(item => item.text), lang);
  const stageName = stageDisplayName(stage, build.stages.indexOf(stage), lang);
  return <>
    <div className="bd-preview-head">
      {build.stages.length > 1 ? <AppSelectControl className="bd-preview-stage-select" aria-label={tt('build.previewStage')} value={stage.id}
        onChange={event => onBrowse(event.target.value)}>
        {build.stages.map((entry, index) => <option value={entry.id} key={entry.id}>{stageDisplayName(entry, index, lang)}</option>)}
      </AppSelectControl> : <strong>{stageName}</strong>}
      <small>Lv{character.level} {classDisplayName(classNames, character.ascendancy_name || character.class_name, lang)}</small>
    </div>
    <dl className="bd-preview-facts">
      <dt>{tt(mainIndex === undefined ? 'build.savedSkills' : 'build.savedMainSkill')}</dt>
      <dd>{(mainIndex === undefined ? [...names].join(' · ') : mainName) || tt('build.skillUnavailable')}</dd>
      <dt>{tt('build.previewEquipment')}</dt>
      <dd>{equipment.length ? equipment.map((item, index) => <div key={`${item.slot}-${index}`} className="bd-preview-item">
        <small>{slotLabel(lang, item.slot)}</small> {itemNames[index] || '—'}
      </div>) : tt('build.noSavedEquipment')}</dd>
    </dl>
    {current ? <small>{tt('build.editingStage')}</small> :
      <Button type="button" size="sm" variant="outline" disabled={busy} onClick={onOpen}>{tt('build.openStage')}</Button>}
  </>;
}

function equipmentRank(item: { slot: string; text: string }) {
  const slot = previewSlots.indexOf(item.slot);
  if (slot === 0) return 0;
  if (rarityOf(item.text) === 'unique') return 1;
  return slot < 0 ? 5 : slot + 1;
}
