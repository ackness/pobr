import { Toggle, ToggleGroup } from '../ui/toggle';
import type { BuildSession } from '../../hooks/useBuildSession';
import { bindT, type Lang } from '../../lib/i18n';
import { hasThirdWeaponSet, hasThirdWeaponSetUnlocked, type WeaponSetNumber } from '../../lib/weaponSets';

export function WeaponSetControl({ session, lang }: { session: BuildSession; lang: Lang }) {
  const tt = bindT(lang);
  const thirdUnlocked = hasThirdWeaponSetUnlocked(session);
  const sets: WeaponSetNumber[] = hasThirdWeaponSet(session) ? [1, 2, 3] : [1, 2];
  return <div className="weapon-set-control">
    <span>{tt('weapons.active')}</span>
    <ToggleGroup className="segmented" aria-label={tt('weapons.active')}
      value={[String(session.activeWeaponSet)]} deselectable={false} disabled={session.busy}
      onValueChange={([next]) => {
        if (next === '1' || next === '2' || (next === '3' && thirdUnlocked)) {
          session.setWeaponSet(Number(next) as WeaponSetNumber);
        }
      }}>
      {sets.map(set => (
        <Toggle
          key={set}
          value={String(set)}
          disabled={set === 3 && !thirdUnlocked}
          title={set === 3 && !thirdUnlocked ? tt('tree.thirdSetLocked') : undefined}
        >
          {tt('weapons.set')} {set}
        </Toggle>
      ))}
    </ToggleGroup>
  </div>;
}
