import type { ClassNames } from '../api/types';
import { localizedName } from './chinese';
import { scopedClassName } from './scriptFallback.mjs';
import { legacyGameLocale } from './gameLocales';
import type { Lang } from './i18n';

/** A displayed name whose game identity is known from where it is shown, not guessed from its text. */
export type GameNameRequest =
  /** A passive node: its PassiveSkills Id (`passive_tree.json` `id`) and its current effective name. */
  | { kind: 'passive'; id: string; name: string }
  /** A line the item classifier or the item format marks as the base type. */
  | { kind: 'base'; name: string; id?: string }
  /** Native ItemClasses.Id; name remains the legacy display fallback for old packs. */
  | { kind: 'itemClass'; id?: string; name: string }
  /** A minion: its game MonsterVarieties Id (the WASM `monster_variety_id`) and English name. Only the
   * `MonsterVarieties.Name` scope names it, the first along the game-text chain that has the record (in
   * the shown script, origin kept); without a record it stays English (no text path). */
  | { kind: 'monster'; id?: string | null; name: string };

/** Class labels share one display boundary across selectors, summaries and sets. */
export function classDisplayName(
  names: ClassNames, english: string, lang: Lang, kind?: 'classes' | 'ascendancies',
): string {
  if (lang === 'en-US') return english;
  const groups = kind ? [kind] : ['ascendancies', 'classes'] as const;
  const locale = legacyGameLocale(lang);
  for (const group of groups) {
    const name = locale && scopedClassName(names, english, group, locale);
    if (name !== undefined) return name;
  }
  const legacy = groups.map(group => names[group][english]).find(Boolean);
  return localizedName(lang, english, legacy);
}
