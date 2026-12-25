import type { GemCatalogEntry } from '../api/types';
import { chineseScript } from './chinese';
import { gameTextChain } from './gameLocales';
import type { Lang } from './i18n';
import type { NativeDisplayTexts } from './nativeDisplayTexts';

const ACTIVE = 'ActiveSkills.Description';
const SUPPORT = 'GemEffects.SupportText';
const COMMAND = 'PoBR.Command.ShortDescription';
type Scope = typeof ACTIVE | typeof SUPPORT;
type DescriptionScopes = Record<Scope, Record<string, string>>;
export type GemAttribute = 'str' | 'dex' | 'int';
export interface GemDescription { text: string; lang: Lang | 'en'; english: boolean; supplement?: true; command?: true }

/** Plain data, so the same index can cross the engine Worker's structured-clone boundary. */
export interface GemDescriptionIndex {
  scopes: DescriptionScopes;
  variants: Record<string, string[]>;
  activeSkills: Record<string, string>;
  requirements: Record<string, GemAttribute[] | null>;
  catalogs: Array<Pick<NativeDisplayTexts, 'locale' | 'scopes'>>;
}

/** Game markup is rendered only at the display boundary; raw English remains source identity.
 * Standard forms are `[A]` and `[A|B]`; also tolerates a missing opening `[` on a `Key|Display]`
 * client typo (e.g. PoE2 1.0.1 `Projectile|Projectiles]`), while any other form (`[A|B|C]`,
 * unpaired `[`, stray `]`) keeps its brackets so the caller rejects it. */
export function renderGemDescription(raw: string): string {
  return raw
    .replace(/\[([^[\]|]*)(?:\|([^[\]|]*))?\]/g, (_match, a: string, b: string | undefined) => b ?? a)
    .replace(/(^|[^[\]|A-Za-z0-9_])([A-Za-z][A-Za-z0-9_]*)\|([^[\]|<>{}\r\n]+)\]/g, '$1$3')
    .replace(/\r\n|\\r\\n|\\n/g, '\n').trim();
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
