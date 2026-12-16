import { compileSearchTerms, matchesSearchTerms, searchMatcher } from './searchMatch';
import type { UniqueEntry, UniqueSelection } from '../api/uniques';
import type { CraftingMetadata } from '../api/itemCrafting';
import type { TradeBase, TradeCatalog } from './tradeOptimizer';
import { basesForSlot } from './tradeOptimizer';
import { equipmentCategory } from './itemCrafting';
import { declaredRequiredLevels, itemRarity, readCopiedItem } from './itemClipboard';

export type CatalogUnique = UniqueEntry & { imported?: { text: string; level?: number } };

/** Preserve exact, user-owned rolls. Local entries never go to the template resolver. */
export function importedUniques(texts: string[], game: CraftingMetadata, jewelsOnly = false): CatalogUnique[] {
  const classes = new Map(game.bases.map(b => [b.name, b.item_class]));
  const seen = new Set<string>();
  const entries: CatalogUnique[] = [];
  for (const text of texts) {
    let normalized: string;
    try { normalized = readCopiedItem(text).normalized; } catch { continue; }
    const [header, name, base, ...body] = normalized.split('\n');
    const rarity = itemRarity(header);
    if (!name || (rarity !== 'UNIQUE' && rarity !== 'RELIC')) continue;
    const itemClass = classes.get(base);
    if (!itemClass || (jewelsOnly && itemClass !== 'Jewel')) continue;
    // Neither expose private IDs in search/translation nor count duplicate copies.
    const raw = [name, base, ...body.filter(line => !/^Unique ID:/i.test(line))].join('\n');
    const key = rarity + '\n' + raw;
    if (seen.has(key)) continue;
    seen.add(key);
    const levels = declaredRequiredLevels(normalized).filter(value => value >= 1 && value <= 100);
    entries.push({ id: -1 - entries.length, name, bases: [{ name: base, item_class: itemClass }], raw,
      item_type: itemClass === 'Jewel' ? 'jewel' : 'item',
      imported: { text, level: levels.length ? Math.max(...levels) : undefined } });
  }
  return entries;
}

const fields = (entry: UniqueEntry, key: string) => entry.raw.split('\n').filter(line => line.startsWith(`${key}:`)).map(line => line.slice(key.length + 1).trim());
const ids = (line: string, key: string): number[] | undefined => {
  const value = line.match(new RegExp(`\\{${key}:([^}]+)\\}`))?.[1];
  return value?.split(',').map(Number);
};
export function uniqueOptions(entry: UniqueEntry) {
  return { variants: fields(entry, 'Variant'), versions: fields(entry, 'Version') };
}
export function uniqueGroups(entry: UniqueEntry, version?: number): { id: number; choices: number[] }[] {
  const groups = new Map<number, Set<number>>();
  for (const line of entry.raw.split('\n')) {
    if (ids(line, 'version') && !ids(line, 'version')!.includes(version ?? 1)) continue;
    for (const id of ids(line, 'group') ?? []) {
      const choices = groups.get(id) ?? new Set<number>();
      for (const variant of ids(line, 'variant') ?? []) choices.add(variant);
      groups.set(id, choices);
    }
  }
  return [...groups].sort(([a], [b]) => a - b).map(([id, choices]) => ({ id, choices: [...choices].sort((a, b) => a - b) }));
}
export function defaultUniqueSelection(entry: UniqueEntry): UniqueSelection {
  const { variants, versions } = uniqueOptions(entry);
  const defaultIndex = (names: string[], key: string) => names.length
    ? Number(fields(entry, key)[0]) || (names.lastIndexOf('Current') >= 0 ? names.lastIndexOf('Current') + 1 : names.length) : undefined;
  const version = defaultIndex(versions, 'Selected Version');
  const alts = ['', ' Two', ' Three', ' Four', ' Five'].flatMap(suffix => fields(entry, `Has Alt Variant${suffix}`)[0] === 'true'
    ? [defaultIndex(variants, `Selected Alt Variant${suffix}`) ?? 1] : []);
  const used = new Set<number>();
  const groups: Record<number, number> = {};
  for (const group of uniqueGroups(entry, version)) {
    const choice = group.choices.find(value => !used.has(value))!;
    groups[group.id] = choice; used.add(choice);
  }
  return { id: entry.id, variant: defaultIndex(variants, 'Selected Variant'), version, alts, groups, rolls: {} };
}

export function selectUniqueVersion(entry: UniqueEntry, selection: UniqueSelection, version: number): UniqueSelection {
  const used = new Set<number>();
  const groups: Record<number, number> = {};
  for (const group of uniqueGroups(entry, version)) {
    const existing = selection.groups[group.id];
    const choice = existing !== undefined && group.choices.includes(existing) && !used.has(existing)
      ? existing
      : group.choices.find(value => !used.has(value))!;
    groups[group.id] = choice; used.add(choice);
  }
  return { ...selection, version, groups, rolls: {} };
}

/** Visibility only; the backend's existing item parser makes the actual selection and resolves values. */
export function uniqueRolls(entry: UniqueEntry, selection: UniqueSelection) {
  const grouped = uniqueGroups(entry, selection.version).length > 0;
  const chosen = [selection.variant, ...selection.alts];
  return entry.raw.split('\n').flatMap((line, index) => {
    const variants = ids(line, 'variant'), versions = ids(line, 'version'), groups = ids(line, 'group');
    if (versions && !versions.includes(selection.version ?? 1)) return [];
    if (groups && !groups.some(group => variants?.includes(selection.groups[group]))) return [];
    if (variants && !groups && (grouped || !chosen.some(value => value !== undefined && variants.includes(value)))) return [];
    return /\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)/.test(line)
      ? [{ index, text: line.replace(/\{[^}]*\}/g, ''), roll: selection.rolls[index] ?? .5 }] : [];
  });
}

export function filterUniques(entries: UniqueEntry[], query: string, itemClass: string, slot: string,
  catalog?: TradeCatalog, localized: ReadonlyMap<number, string> = new Map(),
  normalizedIndex?: ReadonlyMap<number, string>): UniqueEntry[] {
  const terms = normalizedIndex ? compileSearchTerms(query) : null;
  const match = normalizedIndex ? null : searchMatcher(query);
  const allowed = slot && catalog ? new Set(basesForSlot(catalog, slot).map(base => base.name)) : null;
  return entries.filter(entry => (!itemClass || entry.bases.some(base => base.item_class === itemClass))
    && (!allowed || entry.bases.some(base => allowed.has(base.name)))
    && (normalizedIndex
      ? !terms!.length || matchesSearchTerms(normalizedIndex.get(entry.id) ?? '', terms!)
      : match!(entry.name, entry.raw, localized.get(entry.id))));
}

/** Unique-only bases do not belong in trade searches. Add them only to this local preview catalogue. */
export function uniquePreviewCatalog(entries: UniqueEntry[], catalog: TradeCatalog, game: CraftingMetadata): TradeCatalog {
  const known = new Map(catalog.bases.map(base => [base.name, base]));
  const categories = new Map<string, TradeBase>();
  for (const base of game.bases) {
    const template = known.get(base.name);
    if (template && !categories.has(base.item_class)) categories.set(base.item_class, template);
  }
  const add = (base: UniqueEntry['bases'][number]) => {
    if (known.has(base.name)) return;
    const template = categories.get(base.item_class);
    const category = template?.category ?? equipmentCategory(base.item_class);
    if (category) known.set(base.name, { category, domain: template?.domain ?? 'equipment',
      name: base.name, tags: [], implicits: [], level: 1, requirement_known: false });
  };
  // The slot map depends on the loaded data, never on a mutable library.
  for (const base of game.bases) if (base.mod_domain === 1) add(base);
  for (const entry of entries) for (const base of entry.bases) add(base);
  return { ...catalog, bases: [...known.values()] };
}

/** Match resolved modifier prose to its ranged source; only the backend resolves roll values. */
export function resolvedUniqueRolls(ranges: readonly { text: string }[], text: string): (string | undefined)[] {
  const signature = (line: string) => line.replace(/\{[^}]*\}/g, '')
    .replace(/[+-]?\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)/g, '#')
    .replace(/[+-]?\d+(?:\.\d+)?/g, '#').replace(/\s+/g, ' ').trim();
  const lines = text.split('\n').map(line => line.replace(/\{[^}]*\}/g, '').trim());
  const used = new Set<number>();
  return ranges.map(range => {
    const index = lines.findIndex((line, index) => !used.has(index) && signature(line) === signature(range.text));
    if (index < 0) return undefined;
    used.add(index); return lines[index];
  });
}
