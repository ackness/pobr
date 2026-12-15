import type { ClassNames, GemCatalogEntry, PassiveTreeMeta } from '../api/types';
import { chineseScript, localizedName } from './chinese';
import { scopedClassName } from './scriptFallback.mjs';
import { gameTextChain, legacyGameLocale } from './gameLocales';
import type { Lang } from './i18n';
import { listedOrigin, type DisplayText, type NativeDisplayTexts, type TextOrigin } from './nativeDisplayTexts';
import type { CraftingMetadata } from '../api/itemCrafting';
import type { RuntimeRelease } from '../api/runtimeRelease';
import { isRecord as object } from './record';

/** The same gem -> effect links consumed by GameData, including its overlay. */
export interface GemNameLink { id: string; granted_effect_id?: string | null }
export interface GemNameOverride { gem_id: string; granted_effect_id: string }

type Scope = NativeDisplayTexts['scopes'][string];
const own = (scope: Scope, id: string) => Object.hasOwn(scope, id);
const ITEM_CLASSES = 'ItemClasses.Name';

/** Runtime projection drops audit headers; when present, they must agree with the loaded target. */
export function itemClassNames(value: unknown, version: string, target?: RuntimeRelease['target']): Record<string, string> {
  const scopes = object(value) && object(value.scopes) ? value.scopes : null;
  const names = scopes?.[ITEM_CLASSES];
  if (!scopes || Object.keys(scopes).length !== 1 || !object(names)
    || !Object.entries(names).every(([id, english]) => id.trim().length > 0 && typeof english === 'string' && english.trim().length > 0)) {
    throw new Error('Invalid item class name shape');
  }
  if (object(value) && Object.hasOwn(value, '_meta')) {
    const meta = value._meta;
    if (!object(meta) || meta.schema !== 'repoe-item-class-names/v1' || meta.game !== 'poe2'
      || meta.game_patch !== version || (meta.realm !== 'international' && meta.realm !== 'china')
      || target && (meta.game !== target.game || meta.game_patch !== target.game_patch || meta.realm !== target.realm)) {
      throw new Error('Invalid item class name target');
    }
  }
  return names as Record<string, string>;
}

/** Only the exact source-owned base and its current English can supply a name. */
export function nativeCraftBaseNames(data: CraftingMetadata, catalogs: readonly NativeDisplayTexts[]): CraftingMetadata {
  return { ...data, bases: data.bases.map(base => {
    const displayNames = { ...base.display_names };
    for (const catalog of catalogs) {
      const scope = catalog.scopes['BaseItemTypes.Name'];
      if (!scope || !own(scope, base.id)) continue;
      const [english, translated] = scope[base.id];
      displayNames[catalog.locale] = english === base.name && translated?.trim() ? translated : base.name;
    }
    return Object.keys(displayNames).length ? { ...base, display_names: displayNames } : base;
  }) };
}

/** The WASM catalog selects a base but does not expose its id. Keep every linked
 * base consistent with its current English name; never guess a winner by order.
 * undefined means unowned, null means explicitly unresolved. */
function linkedName(scope: Scope, ids: readonly string[], english: string): string | null | undefined {
  if (!ids.some(id => own(scope, id))) return undefined;
  const possible = ids.filter(id => !own(scope, id) || scope[id][0] === null || scope[id][0] === english);
  if (!possible.length || possible.some(id => !own(scope, id) || scope[id][0] !== english || !scope[id][1]?.trim())) return null;
  const translations = new Set(possible.map(id => scope[id][1]!));
  return translations.size === 1 ? [...translations][0] : null;
}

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

/** An explicit id field opts into strict resolution, including an empty or undefined id. */
const itemClassIdRequest = (request: GameNameRequest): request is Extract<GameNameRequest, { kind: 'itemClass' }> =>
  request.kind === 'itemClass' && Object.hasOwn(request, 'id');

/** The supplement origin of a resolved name: the scope record's, or for a base line the first linked
 * id's that lists one (`null` = official). */
function scopeOrigin(catalog: NativeDisplayTexts, scope: string, ids: readonly string[]): TextOrigin | null {
  const origins = catalog.origins?.scopes?.[scope];
  const listed = ids.map(id => listedOrigin(origins, id));
  return listed.includes('agent') ? 'agent' : listed.includes('human') ? 'human' : null;
}

/** One id-scoped record checked against the English being shown. A different
 * English means the id now shows another text (a transformed node or stale
 * catalog): that record says nothing about it. */
function scopedName(scope: Scope | undefined, id: string, english: string): string | null | undefined {
  if (!scope || !own(scope, id)) return undefined;
  const [source, translated] = scope[id];
  if (source !== null && source !== english) return undefined;
  return source === english && translated?.trim() ? translated : null;
}

/** Id-scoped names from each locale's own catalog (a minion's along its game-text chain, converted to
 * its script). undefined means unowned (use the text path), null means explicitly unresolved (show
 * English). */
export class NativeNameIndex {
  private readonly catalogs = new Map<Lang, NativeDisplayTexts>();
  private readonly baseIds = new Map<string, string[]>();
  private readonly itemClasses?: Readonly<Record<string, string>>;

  constructor(catalogs: readonly NativeDisplayTexts[], bases: readonly { id: string; name: string }[] = [],
    itemClasses?: Readonly<Record<string, string>>) {
    this.itemClasses = itemClasses;
    for (const catalog of catalogs) {
      if (this.catalogs.has(catalog.locale)) throw new Error('Duplicate native display locale');
      this.catalogs.set(catalog.locale, catalog);
    }
    for (const base of bases) {
      const ids = this.baseIds.get(base.name) ?? [];
      ids.push(base.id);
      this.baseIds.set(base.name, ids);
    }
  }

  resolve(request: GameNameRequest, lang: Lang): string | null | undefined {
    const resolved = this.resolveDetailed(request, lang);
    return resolved && resolved.text;
  }

  /** {@link resolve} with the origin of the record that named it: `{text, origin}` when the catalog
   * names it, `null` when it owns it but leaves it unresolved (show English), undefined when unowned. */
  resolveDetailed(request: GameNameRequest, lang: Lang): DisplayText | null | undefined {
    const primary = this.resolveInLocale(request, lang);
    if (lang === 'zh-CN' && !primary && request.kind !== 'monster') {
      const literal = this.catalogs.get(lang)?.entries[request.name];
      if (primary === undefined && literal?.trim() && literal !== request.name) return primary;
      const traditional = this.resolveInLocale(request, 'zh-TW');
      if (traditional) return { ...traditional, text: chineseScript(traditional.text, lang) };
    }
    return primary;
  }

  private resolveInLocale(request: GameNameRequest, lang: Lang): DisplayText | null | undefined {
    const catalog = this.catalogs.get(lang);
    if (this.itemClasses !== undefined && itemClassIdRequest(request)) {
      if (lang === 'en-US') return undefined;
      const id = request.id;
      if (!id || !Object.hasOwn(this.itemClasses, id)) return null;
      const text = scopedName(catalog?.scopes[ITEM_CLASSES], id, this.itemClasses[id]);
      return typeof text === 'string' ? { text, origin: scopeOrigin(catalog!, ITEM_CLASSES, [id]) } : null;
    }
    if (request.kind === 'monster') {
      // Minion names were never translated by text; only an exact variety record names one. A locale
      // without its own record takes its chain's next one converted to its script, as other game
      // text does; a record left unresolved (null) keeps English.
      if (lang === 'en-US' || !request.name) return undefined;
      if (!request.id) return null;
      for (const code of gameTextChain(lang)) {
        const source = this.catalogs.get(code as Lang);
        const text = source && scopedName(source.scopes['MonsterVarieties.Name'], request.id, request.name);
        if (text === null && !(lang === 'zh-CN' && code === lang)) return null;
        if (text) return { text: code === lang ? text : chineseScript(text, lang),
          origin: scopeOrigin(source!, 'MonsterVarieties.Name', [request.id]) };
      }
      return null;
    }
    if (!catalog || !request.name) return undefined;
    if (request.kind === 'passive') {
      const text = scopedName(catalog.scopes['PassiveSkills.Name'], request.id, request.name);
      return typeof text === 'string' ? { text, origin: scopeOrigin(catalog, 'PassiveSkills.Name', [request.id]) } : text;
    }
    if (request.kind === 'itemClass') {
      const key = request.name.replace(/\s/g, '').toLowerCase();
      const matches = Object.entries(catalog.scopes['ItemClasses.Name'] ?? {}).filter(([, [english]]) =>
        english?.replace(/\s/g, '').toLowerCase() === key);
      if (!matches.length) return undefined;
      const texts = new Set(matches.map(([, pair]) => pair[1]));
      return texts.size === 1 && matches[0][1][1] ? { text: matches[0][1][1], origin: scopeOrigin(catalog, 'ItemClasses.Name', matches.map(([id]) => id)) } : null;
    }
    const scope = catalog.scopes['BaseItemTypes.Name'];
    if (request.id !== undefined) {
      if (!this.baseIds.get(request.name)?.includes(request.id)) return null;
      const text = scopedName(scope, request.id, request.name);
      return text ? { text, origin: scopeOrigin(catalog, 'BaseItemTypes.Name', [request.id]) } : null;
    }
    if (!scope) return undefined;
    const ids = this.baseIds.get(request.name) ?? [];
    const text = linkedName(scope, ids, request.name);
    return typeof text === 'string' ? { text, origin: scopeOrigin(catalog, 'BaseItemTypes.Name', ids.filter(id => own(scope, id))) } : text;
  }

  /** `translateNames` in two steps: `pending` are the distinct English names the catalog does not own,
   * and those it names with a supplement (a passive or base record with an origin); `merge` takes their
   * text-path translations, in `pending` order, and returns every displayed name (`mergeDetailed` the
   * same with origins: a text-path name keeps its line's origin). A supplement never overrides
   * official text: a supplement record yields to a text-path translation that is official. */
  split(requests: readonly GameNameRequest[], lang: Lang): {
    pending: string[];
    merge: (texts: readonly string[]) => string[];
    mergeDetailed: (texts: readonly DisplayText[]) => DisplayText[];
  } {
    const scoped = requests.map(request => this.resolveDetailed(request, lang));
    // A source-bound class never borrows a text-path translation, including supplements.
    const textPath = requests.map((request, index) => !(request.kind === 'base' && request.id !== undefined)
      && !(this.itemClasses !== undefined && itemClassIdRequest(request))
      && (scoped[index] === undefined || (request.kind !== 'monster' && !!scoped[index]?.origin)));
    // A tree repeats names (many "Mana Regeneration" nodes): translate each once.
    const pending = [...new Set(requests.filter((_, index) => textPath[index]).map(request => request.name))];
    const mergeDetailed = (texts: readonly DisplayText[]) => {
      const byName = new Map(pending.map((name, index) => [name, texts[index] ?? { text: name, origin: null }]));
      return requests.map((request, index) => {
        const english = { text: request.name, origin: null };
        const rendered = textPath[index] ? byName.get(request.name) ?? english : undefined;
        const record = scoped[index];
        if (record === undefined) return rendered ?? english;
        return record && rendered && rendered.origin === null && rendered.text !== request.name ? rendered : record ?? english;
      });
    };
    return { pending, mergeDetailed,
      merge: texts => mergeDetailed(texts.map(text => ({ text, origin: null }))).map(name => name.text) };
  }
}

export function nativeGemNames(
  entries: readonly GemCatalogEntry[], gems: readonly GemNameLink[], overrides: readonly GemNameOverride[],
  catalogs: readonly NativeDisplayTexts[],
): GemCatalogEntry[] {
  const byGem = new Map(overrides.map(link => [link.gem_id, link.granted_effect_id]));
  const byEffect = new Map<string, Set<string>>();
  for (const gem of gems) {
    const effect = byGem.get(gem.id) ?? gem.granted_effect_id;
    if (!effect) continue;
    const ids = byEffect.get(effect) ?? new Set<string>();
    ids.add(gem.id);
    byEffect.set(effect, ids);
  }
  return entries.map(entry => {
    const result = { ...entry }, ids = [...(byEffect.get(entry.skill_id) ?? [])];
    for (const catalog of catalogs) {
      const scope = catalog.scopes['BaseItemTypes.Name'];
      if (!scope) continue;
      const name = linkedName(scope, ids, entry.name);
      if (name !== undefined) {
        if (name === null && catalog.locale === 'zh-CN') {
          const tw = catalogs.find(other => other.locale === 'zh-TW')?.scopes['BaseItemTypes.Name'];
          if (tw && linkedName(tw, ids, entry.name)) {
            result.name_zh_cn = null;
            continue;
          }
        }
        result[catalog.locale === 'zh-CN' ? 'name_zh_cn' : 'name_zh_tw'] = name ?? entry.name;
      }
    }
    if (![result.name_zh_cn, result.name_zh_tw].some(name => name?.trim() && name !== entry.name)) {
      for (const catalog of catalogs) {
        const scope = catalog.scopes['PoBR.BaseItemTypes.Name'];
        const name = scope && linkedName(scope, ids, entry.name);
        if (!name) continue;
        result[catalog.locale === 'zh-CN' ? 'name_zh_cn' : 'name_zh_tw'] = name;
        result.supplemented_name = true;
      }
    }
    return result;
  });
}

export function nativeClassNames(
  legacy: ClassNames, meta: PassiveTreeMeta, catalogs: readonly NativeDisplayTexts[],
): ClassNames {
  const locales: NonNullable<ClassNames['locales']> = {};
  for (const catalog of catalogs) {
    const classes: Record<string, string | null> = Object.create(null);
    const ascendancies: Record<string, string | null> = Object.create(null);
    const characterScope = catalog.scopes['Characters.Name'];
    const ascendancyScope = catalog.scopes['Ascendancy.Name'];
    for (const character of meta.classes) {
      // PassiveClass has no Characters.Id. Use only its unique current English
      // within Characters.Name. A null literal entry can come from another table
      // using the same English (Words "Shadow" is 阴影, the class is 暗影), so it
      // blocks a unique scope match only when this scope also holds a record
      // without English, which may be a rejected duplicate candidate.
      if (characterScope) {
        const matches = Object.values(characterScope).filter(([english]) => english === character.name);
        const hidden = catalog.entries[character.name] === null
          && Object.values(characterScope).some(([english]) => english === null);
        if (matches.length || catalog.entries[character.name] === null) {
          classes[character.name] = matches.length === 1 && !hidden && matches[0][1]?.trim() ? matches[0][1] : null;
        }
      }
      for (const ascendancy of character.ascendancies ?? []) {
        if (!ascendancyScope || !own(ascendancyScope, ascendancy.id)) continue;
        const pair = ascendancyScope[ascendancy.id];
        const name = pair[0] === ascendancy.name ? pair[1] : null;
        ascendancies[ascendancy.name] = Object.hasOwn(ascendancies, ascendancy.name)
          && ascendancies[ascendancy.name] !== name ? null : name;
      }
    }
    locales[catalog.locale] = { classes, ascendancies };
  }
  return { ...legacy, locales };
}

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
