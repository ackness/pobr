import type { BuildEvent } from '../api/types';
import { bindT, type Lang } from './i18n';
import { formatStatValue } from './statDisplay';

/** Per-trigger values have no action rate. Never rank these as sustained DPS. */
export function buildEventNote(event: BuildEvent, lang: Lang): string {
  const tt = bindT(lang);
  if (event.kind === 'thorns') {
    return event.average_hit == null ? tt('event.thorns')
      : tt('event.thornsHit', { value: formatStatValue(event.average_hit, 'float2', lang) });
  }
  return event.chance_percent == null ? tt('event.explode')
    : tt('event.explodeChance', { value: formatStatValue(event.chance_percent, 'percent', lang) });
}
