import type { BuildSession } from './useBuildSession';
import { nameParts, rarityOf, useLocalizedLines, useLocalizedNames } from './useLocalizedLines';
import { grantedSourceLabel, type Lang } from '../lib/i18n';
import { itemBaseRequest } from '../lib/itemLineLocalization.mjs';
import { markUntranslated } from '../lib/skillNames';
import { allEquippedItems } from '../lib/weaponSets';

/** Match all weapon sets. A rare title is randomly generated, so use its
 * identified base for the localized badge and retain the original in the item. */
export function useGrantedSourceLabels(session: BuildSession, lang: Lang) {
  const items = allEquippedItems(session)
    .map(({ text }) => ({ text, parts: nameParts(text) }));
  const sources = session.socketGroups.map(({ source }) => {
    const detail = source?.match(/^Item:[^:]*:(.+)$/)?.[1];
    if (!detail) return null;
    const [name, base] = detail.split(',').map(part => part.trim());
    const item = items.find(({ parts }) => parts[0] === name && (!base || parts[1] === base));
    const rare = item && rarityOf(item.text) === 'rare';
    return { name, base: item?.parts[1] ?? base, text: item?.text ?? '', rare };
  });
  const names = useLocalizedLines(sources.map(s => s && !s.rare ? s.name : ''), lang);
  const bases = useLocalizedNames(sources.flatMap(s => s?.base ? [itemBaseRequest(s.base, s.text)] : []), lang);
  let baseIndex = 0;
  return session.socketGroups.map(({ source }, index) => {
    const item = sources[index];
    if (!item) return grantedSourceLabel(lang, source);
    const base = item.base && bases[baseIndex++];
    const translated = names[index];
    const label = translated && translated !== item.name ? translated
      : lang !== 'en-US' && base && base !== item.base ? base
      : markUntranslated(item.name, item.name, lang);
    return grantedSourceLabel(lang, `Item:0:${label}`);
  });
}
