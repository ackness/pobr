import { Toggle, ToggleGroup } from '../ui/toggle';
import { AppTooltip } from '../shared/controls';
import { bindT, type Lang } from '../../lib/i18n';
import type { WeaponSetNumber } from '../../lib/weaponSets';
import {
  WEAPON_SET_STYLES,
  type TreeWeaponViewMode,
  type TreeWeaponViewSelection,
} from './weaponSetView';

interface Props {
  viewMode: TreeWeaponViewMode;
  activeWeaponSet: WeaponSetNumber;
  hasThirdSet: boolean;
  thirdSetUnlocked: boolean;
  exclusiveCounts: readonly [number, number, number];
  exclusiveOnly: boolean;
  disabled?: boolean;
  lang: Lang;
  onSelect: (selection: TreeWeaponViewSelection) => void;
  onExclusiveOnlyChange: (exclusiveOnly: boolean) => void;
}

function SetSwatch({ set }: { set: WeaponSetNumber }) {
  const style = WEAPON_SET_STYLES[set];
  const dash = set === 1 ? undefined : set === 2 ? '5 3' : '2 2.5';
  return (
    <svg className="tree-weapon-swatch" viewBox="0 0 18 6" aria-hidden="true">
      <line
        x1="1"
        y1="3"
        x2="17"
        y2="3"
        stroke={style.color}
        strokeWidth="2.5"
        strokeLinecap="round"
        strokeDasharray={dash}
      />
    </svg>
  );
}

export function TreeWeaponViewControl({
  viewMode,
  activeWeaponSet,
  hasThirdSet,
  thirdSetUnlocked,
  exclusiveCounts,
  exclusiveOnly,
  disabled,
  lang,
  onSelect,
  onExclusiveOnlyChange,
}: Props) {
  const tt = bindT(lang);
  const sets: WeaponSetNumber[] = hasThirdSet ? [1, 2, 3] : [1, 2];
  const currentValue = viewMode === 'active' ? String(activeWeaponSet) : String(viewMode);
  const exclusiveToggleDisabled = Boolean(disabled || viewMode === 'shared');

  return (
    <div className="tree-weapon-view" role="group" aria-label={tt('tree.weaponView')}>
      <ToggleGroup
        className="segmented segmented--sm tree-weapon-view-group"
        aria-label={tt('tree.weaponView')}
        value={[currentValue]}
        deselectable={false}
        disabled={disabled}
        onValueChange={([next]) => {
          if (next === 'all' || next === 'shared') {
            onSelect(next);
          } else if (next === '1' || next === '2' || (next === '3' && thirdSetUnlocked)) {
            onSelect(Number(next) as WeaponSetNumber);
          }
        }}
      >
        <Toggle value="all">{tt('tree.viewAll')}</Toggle>
        <Toggle value="shared">{tt('tree.viewShared')}</Toggle>
        {sets.map((set) => {
          const count = exclusiveCounts[set - 1];
          const locked = set === 3 && !thirdSetUnlocked;
          const label = tt('tree.viewSetShort').replace('{set}', String(set));
          const fullLabel = set === 1 ? tt('tree.set1') : set === 2 ? tt('tree.set2') : tt('tree.set3');
          return (
            <Toggle
              key={set}
              value={String(set)}
              disabled={locked}
              title={locked ? tt('tree.thirdSetLocked') : undefined}
              aria-label={count > 0 ? `${fullLabel} (${count})` : fullLabel}
              data-weapon-set={set}
            >
              <SetSwatch set={set} />
              <span>{label}</span>
              {count > 0 && <span className="tree-weapon-count" aria-hidden="true">{count}</span>}
            </Toggle>
          );
        })}
      </ToggleGroup>
      <AppTooltip content={tt('tree.viewExclusiveOnlyHint')}>
        <Toggle
          className="tree-exclusive-toggle"
          variant="outline"
          size="sm"
          pressed={viewMode !== 'shared' && exclusiveOnly}
          disabled={exclusiveToggleDisabled}
          onPressedChange={onExclusiveOnlyChange}
        >
          {tt('tree.viewExclusiveOnly')}
        </Toggle>
      </AppTooltip>
    </div>
  );
}
