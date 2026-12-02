import { messages, statNameLabel as sharedStatNameLabel, bindT, type Lang } from '../../lib/i18n';
import type { Messages } from '../../locales';

export function calcsLabel(lang: Lang, key: keyof Messages['calcs']): string {
  return messages(lang, 'calcs')[key];
}

export function statNameLabel(lang: Lang, id: string): string {
  return id === 'TotalDPS' ? bindT(lang)('calcs.hitDps') : sharedStatNameLabel(lang, id);
}
