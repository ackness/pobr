import type { GemCatalogEntry } from '../api/types';
import { chineseScript } from './chinese';
import { gameTextChain } from './gameLocales';
import type { Lang } from './i18n';
import type { GemNameLink, GemNameOverride } from './nativeDisplayNames';
import type { NativeDisplayTexts } from './nativeDisplayTexts';
import { isRecord as object } from './record';

const ACTIVE = 'ActiveSkills.Description';
const SUPPORT = 'GemEffects.SupportText';
const COMMAND = 'PoBR.Command.ShortDescription';
type Scope = typeof ACTIVE | typeof SUPPORT;
type DescriptionScopes = Record<Scope, Record<string, string>>;
export type GemAttribute = 'str' | 'dex' | 'int';
export interface GemDescription { text: string; lang: Lang | 'en'; english: boolean; supplement?: true; command?: true }
export interface GemDescriptionLink extends GemNameOverride { variant_id: string }
export interface GemRequirementLink extends GemNameLink { str_pct?: number; dex_pct?: number; int_pct?: number }

/** Plain data, so the same index can cross the engine Worker's structured-clone boundary. */
export interface GemDescriptionIndex {
  scopes: DescriptionScopes;
  variants: Record<string, string[]>;
  activeSkills: Record<string, string>;
  requirements: Record<string, GemAttribute[] | null>;
  catalogs: Array<Pick<NativeDisplayTexts, 'locale' | 'scopes'>>;
}

/** Game markup is rendered only at the display boundary; raw English remains source identity.
 * Only `[A]` and `[A|B]` exist: any other form (`[A|B|C]`) keeps its brackets, so the caller rejects it. */
export function renderGemDescription(raw: string): string {
  return raw.replace(/\[([^[\]|]*)(?:\|([^[\]|]*))?\]/g, (_match, a: string, b: string | undefined) => b ?? a)
    .replace(/\r\n|\\r\\n|\\n/g, '\n').trim();
}

export function gemDescriptionScopes(value: unknown): DescriptionScopes {
  const scopes = object(value) && object(value.scopes) ? value.scopes : null;
  if (!scopes || Object.keys(scopes).length !== 2 || ![ACTIVE, SUPPORT].every(key => {
    const scope = scopes[key];
    return Object.hasOwn(scopes, key) && object(scope)
      && Object.values(scope).every(text => typeof text === 'string' && text.trim().length > 0);
  })) {
    throw new Error('Invalid gem description shape');
  }
  return scopes as DescriptionScopes;
}

export function buildGemDescriptionIndex(
  descriptions: unknown, links: readonly GemDescriptionLink[], activeSkills: Readonly<Record<string, string | null>>,
  catalogs: readonly NativeDisplayTexts[], gems: readonly GemRequirementLink[],
): GemDescriptionIndex {
  const scopes = gemDescriptionScopes(descriptions);
  const describedActiveSkills = Object.fromEntries(Object.entries(activeSkills)
    .filter((entry): entry is [string, string] => entry[1] !== null && Object.hasOwn(scopes[ACTIVE], entry[1])));
  const variants: GemDescriptionIndex['variants'] = Object.create(null);
  for (const link of links) {
    const ids = variants[link.granted_effect_id] ??= [];
    if (!ids.includes(link.variant_id)) ids.push(link.variant_id);
  }
  const overrides = new Map(links.map(link => [link.gem_id, link.granted_effect_id]));
  const requirements: GemDescriptionIndex['requirements'] = Object.create(null);
  for (const gem of gems) {
    const effect = overrides.get(gem.id) ?? gem.granted_effect_id;
    if (!effect) continue;
    const attrs = (['str', 'dex', 'int'] as const).filter(attr => (gem[`${attr}_pct`] ?? 0) > 0);
    if (!Object.hasOwn(requirements, effect)) requirements[effect] = attrs;
    else if (JSON.stringify(requirements[effect]) !== JSON.stringify(attrs)) requirements[effect] = null;
  }
  return { scopes, variants, activeSkills: describedActiveSkills, requirements,
    catalogs: catalogs.map(({ locale, scopes }) => ({ locale, scopes: {
      [ACTIVE]: scopes[ACTIVE] ?? {}, [SUPPORT]: scopes[SUPPORT] ?? {},
      ...Object.fromEntries([`PoBR.${ACTIVE}`, `PoBR.${SUPPORT}`, COMMAND]
        .filter(key => scopes[key]).map(key => [key, scopes[key]])),
    } })) };
}

/** Optional pack member: no dependent files are read when the inventory lacks descriptions. */
export async function loadGemDescriptionIndex(
  files: readonly string[], readJson: (path: string) => Promise<unknown>,
  catalogs: () => Promise<readonly NativeDisplayTexts[]>,
): Promise<GemDescriptionIndex | null> {
  if (!files.includes('overlay/gem_descriptions.json')) return null;
  const optional = (path: string, fallback: unknown) => files.includes(path) ? readJson(path) : Promise.resolve(fallback);
  const [descriptions, effects, activeSkills, gems, display] = await Promise.all([
    readJson('overlay/gem_descriptions.json'), optional('overlay/gem_effects.json', { gems: [] }),
    optional('base/granted_effects.json', []).then(rows => Object.fromEntries(
      (rows as Array<{ id: string; active_skill?: string | null }>).map(row => [row.id, row.active_skill ?? null]))),
    optional('base/skill_gems.json', []), catalogs(),
  ]);
  return buildGemDescriptionIndex(descriptions, (effects as { gems: GemDescriptionLink[] }).gems,
    activeSkills, display, gems as GemRequirementLink[]);
}

function resolveMember(index: GemDescriptionIndex, scope: Scope | typeof COMMAND, id: string, raw: string, lang: Lang): GemDescription | null {
  const text = renderGemDescription(raw);
  if (!text || /[[\]]/.test(text)) return null;
  const english: GemDescription = { text, lang: 'en', english: true };
  const keys = scope === COMMAND ? [COMMAND] : [scope, `PoBR.${scope}`];
  for (const key of keys) {
    for (const code of gameTextChain(lang)) {
      const record = index.catalogs.find(catalog => catalog.locale === code)?.scopes[key]?.[id];
      if (!record || record[0] !== raw) continue;
      const translated = renderGemDescription(record[1] ?? '');
      if (!translated || translated === text) {
        if (lang === 'zh-CN') continue;
        break;
      }
      if (/[[\]]/.test(translated)) continue;
      const shown = code === lang ? translated : chineseScript(translated, lang);
      if (shown === text) break;
      const supplement = scope === COMMAND ? code === 'zh-CN' : key !== scope;
      return { text: shown, lang, english: false, ...(supplement && { supplement: true }) };
    }
  }
  return english;
}

// The command itself has no Description. A facts-pinned link supplies the
// commanded skill's ShortDescription per variant, never on a shared active ID.
function commandDescription(index: GemDescriptionIndex, variants: string[], lang: Lang): GemDescription | null {
  let first: GemDescription | null = null;
  let source: string | undefined;
  for (const id of variants) {
    const sources = index.catalogs.map(catalog => catalog.scopes[COMMAND]?.[id]?.[0]).filter(Boolean);
    const raw = sources[0];
    if (!raw || sources.some(value => value !== raw) || (source && source !== raw)) return null;
    const value = resolveMember(index, COMMAND, id, raw, lang);
    if (!value || (first && (first.text !== value.text || first.lang !== value.lang))) return null;
    source = raw;
    first = value;
  }
  return first && { ...first, command: true };
}

/** Resolve every English-bearing variant independently, then require consensus. Never pick by order. */
export function gemDescription(index: GemDescriptionIndex, gem: Pick<GemCatalogEntry, 'skill_id' | 'is_support'>, lang: Lang): GemDescription | null {
  const scope = gem.is_support ? SUPPORT : ACTIVE;
  const active = index.activeSkills[gem.skill_id];
  const ids = gem.is_support ? index.variants[gem.skill_id] ?? [] : active ? [active] : [];
  const members = ids.filter(id => Object.hasOwn(index.scopes[scope], id));
  if (!members.length) return gem.is_support ? null : commandDescription(index, index.variants[gem.skill_id] ?? [], lang);
  const raw = index.scopes[scope][members[0]];
  if (!members.every(id => index.scopes[scope][id] === raw)) return null;
  const resolved = members.map(id => resolveMember(index, scope, id, raw, lang));
  const first = resolved[0];
  if (!first) return null;
  if (!resolved.every(value => value?.text === first.text && value?.lang === first.lang && value?.english === first.english))
    return resolveMember(index, scope, members[0], raw, 'en-US');
  return resolved.some(value => value?.supplement) ? { ...first, supplement: true } : first;
}
