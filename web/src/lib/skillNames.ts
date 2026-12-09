import { localizedName } from './chinese';
import type { GemCatalogEntry } from '../api/types';
import { t, type Lang } from './i18n';
import {
  gemDisplayNameWith,
  isSyntheticSkill,
  markUntranslatedWith,
  normalizeGemName,
  prettySkillId,
  skillDisplayNameWith,
} from './skillDisplayCore.mjs';

export { isSyntheticSkill, prettySkillId, normalizeGemName };

export function gemDisplayName(entry: GemCatalogEntry, lang: Lang): string {
  return gemDisplayNameWith(entry, lang, localizedName, t);
}

export function markUntranslated(name: string, original: string, lang: Lang): string {
  return markUntranslatedWith(name, original, lang, t);
}

/** Forms share the gem/effect resolver before falling back to the original label. */
export function skillFormName(label: string, id: string, lang: Lang, catalog: ReadonlyMap<string, GemCatalogEntry>): string {
  if (lang === 'en-US') return normalizeGemName(label);
  const primary = catalog.get(id);
  if (primary && (label === primary.name || label === prettySkillId(id))) return gemDisplayName(primary, lang);
  const named = [...new Set([...catalog.values()].filter(gem => label === gem.name).map(gem => gemDisplayName(gem, lang)))];
  if (named.length === 1) return named[0];
  const forms = { Projectile: 'skills.formProjectile', Explosion: 'skills.formExplosion' } as const;
  if (Object.hasOwn(forms, label)) return t(lang, forms[label as keyof typeof forms]);
  const fallback = normalizeGemName(label);
  return catalog.size ? markUntranslated(fallback, fallback, lang) : fallback;
}

/** Resolve secondary skills through the data's gem links, without inventing picker entries. */
export function skillDisplayName(id: string, lang: Lang, byId: ReadonlyMap<string, GemCatalogEntry>, originalName?: string): string {
  return skillDisplayNameWith(id, lang, byId, localizedName, t, originalName);
}
