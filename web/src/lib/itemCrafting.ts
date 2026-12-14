import type { CraftingMetadata } from '../api/itemCrafting';
import { basesForSlot, type TradeBase, type TradeCatalog } from './tradeOptimizer';
import { bindT, slotLabel, type Lang } from './i18n';
import { legacyGameLocale } from './gameLocales';
import { chineseScript } from './chinese';

export interface CraftBase extends TradeBase {
  id: string; itemClass: string; displayNames?: CraftingMetadata['bases'][number]['display_names'];
  dropLevel?: number; missingImplicits?: number;
}
export interface CraftCatalog extends TradeCatalog { bases: CraftBase[]; missingMods: number }
export function craftBaseDisplayName(base: CraftBase, lang: Lang, fallback: string): string {
  const locale = legacyGameLocale(lang);
  const preferred = locale && base.displayNames?.[locale];
  const traditional = base.displayNames?.['zh-TW'];
  if (locale === 'zh-CN' && !preferred && fallback !== base.name && /\p{Script=Han}/u.test(fallback)) return fallback;
  if (locale === 'zh-CN' && (!preferred || preferred === base.name) && traditional && traditional !== base.name) {
    return chineseScript(traditional, lang);
  }
  return preferred ?? fallback;
}

const fixedItemClassLabel = (name: string, lang: Lang) =>
  name.replace(/\s/g, '') === 'BodyArmour' ? slotLabel(lang, 'bodyarmour') : undefined;

/** Whole-name aliases select old language-pack rows; an existing UI term stays the display fallback. */
export const itemClassName = (name: string, lang?: Lang) => (lang ? fixedItemClassLabel(name, lang) : undefined) ?? ({
  Amulet: 'Amulets', Belt: 'Belts', BodyArmour: 'Body Armours',
  Boots: 'Boots', Gloves: 'Gloves', Helmet: 'Helmets', Ring: 'Rings',
  LifeFlask: 'Life Flasks', ManaFlask: 'Mana Flasks', Charm: 'Charms',
  OneHandSword: 'One Hand Swords', TwoHandSword: 'Two Hand Swords', Dagger: 'Daggers', TrapTool: 'Traps', OneHandAxe: 'One Hand Axes',
  TwoHandAxe: 'Two Hand Axes', OneHandMace: 'One Hand Maces', TwoHandMace: 'Two Hand Maces',
  Bow: 'Bows', Crossbow: 'Crossbows', Staff: 'Staves', Wand: 'Wands', Sceptre: 'Sceptres',
  Shield: 'Shields', TowerShield: 'Tower Shields', CrestShield: 'Crest Shields',
  Targe: 'Targes', Buckler: 'Bucklers', Quiver: 'Quivers', Spear: 'Spears', Quarterstaff: 'Quarterstaves',
} as Record<string, string>)[name.replace(/\s/g, '')] ?? name;

export function itemNameLabel(original: string, translated: string | undefined, lang: Lang): string {
  if (lang === 'en-US' || (translated === original && /\p{Script=Han}/u.test(original) && !/[A-Za-z]/.test(original))) return original;
  return translated && translated !== original && !/[A-Za-z]{2,}/.test(translated)
    ? translated : `${original}（${bindT(lang)('items.originalName')}）`;
}

/** Only the crafter opts into source-name priority; legacy catalogues keep their fixed UI terms. */
export function itemClassLabel(original: string, translated: string | undefined, lang: Lang, preferTranslation = false): string {
  const shown = itemNameLabel(original, translated, lang);
  if (preferTranslation && lang !== 'en-US' && translated && shown === translated) return shown;
  const fixed = fixedItemClassLabel(original, lang);
  if (fixed) return fixed;
  return lang === 'en-US' ? original.replace(/([a-z])([A-Z])/g, '$1 $2') : shown;
}

export function defaultCraftClass(catalog: CraftCatalog, slot: string | null | undefined, text?: string): string {
  const header = text?.split('\n').map(line => line.trim()).filter(Boolean);
  const name = header?.[/^Rarity: (NORMAL|MAGIC)$/i.test(header[0]) ? 1 : 2];
  const equipped = name && [...catalog.bases].sort((a, b) => b.name.length - a.name.length).find(base =>
    name === base.name || (/^Rarity: MAGIC$/i.test(header![0]) && (name.endsWith(` ${base.name}`) || name.startsWith(`${base.name} of `) || name.includes(` ${base.name} of `))));
  if (equipped) return equipped.itemClass;
  const allowed = slot ? basesForSlot(catalog, slot) : [];
  return catalog.bases.find(base => allowed.some(candidate => candidate.name === base.name))?.itemClass
    ?? (catalog.bases.some(base => base.itemClass === 'Ring') ? 'Ring' : catalog.bases[0]?.itemClass ?? '');
}

// Slot families for local drafts. No trade API category or stat ID is inferred.
const equipmentCategories = new Map(Object.entries({
  'One Hand Sword': 'weapon.onesword', 'Two Hand Sword': 'weapon.twosword',
  Dagger: 'weapon.dagger', TrapTool: 'weapon.traptool', Spear: 'weapon.spear',
  'One Hand Mace': 'weapon.onemace', 'Two Hand Mace': 'weapon.twomace',
  Crossbow: 'weapon.crossbow', Bow: 'weapon.bow', Warstaff: 'weapon.warstaff',
  Wand: 'weapon.wand', Staff: 'weapon.staff', Sceptre: 'weapon.sceptre', Talisman: 'weapon.talisman',
  'Body Armour': 'armour.chest', Gloves: 'armour.gloves', Helmet: 'armour.helmet', Boots: 'armour.boots',
  Shield: 'armour.shield', Targe: 'armour.shield', Buckler: 'armour.shield', Focus: 'armour.focus',
  TowerShield: 'armour.shield', CrestShield: 'armour.shield', Quiver: 'armour.quiver',
  Amulet: 'accessory.amulet', Belt: 'accessory.belt', Ring: 'accessory.ring',
}));

export function equipmentCategory(itemClass: string) {
  return equipmentCategories.get(itemClass);
}

function equipmentBase(base: CraftingMetadata['bases'][number]): TradeBase | undefined {
  const category = equipmentCategory(base.item_class);
  const id = base.id.split('/').at(-1) ?? '';
  // Keep unique-only, special and unreleased placeholders out of the rare crafter.
  if (!category || base.mod_domain !== 1 || !base.drop_level || base.drop_level > 100
    || !/^Four[A-Za-z]+\d/.test(id) || /Unique|Demigod|Ascendancy/.test(id)) return;
  return { name: base.name, category, level: 1, requirement_known: false,
    tags: base.tags, affix_limit: 3, implicits: base.implicits ?? [] };
}

/** Project only onto local drafts. The market's stat IDs and queryable bases remain independent. */
export function craftingCatalog(game: CraftingMetadata, display: TradeCatalog, jewelsOnly = false): CraftCatalog {
  const basesByName = new Map(display.bases.map(base => [base.name, base]));
  const ambiguous = new Set<string>();
  const seen = new Set<string>();
  for (const base of game.bases) {
    if (seen.has(base.name)) ambiguous.add(base.name);
    seen.add(base.name);
  }
  // Text imports resolve colliding names to the last game record in BuildData too.
  const canonicalBases = [...new Map(game.bases.map(base => [base.name, base])).values()];
  const bases = canonicalBases.flatMap(base => {
    const legacy = basesByName.get(base.name);
    if (jewelsOnly && legacy?.category !== 'jewel') return [];
    const shown = legacy ?? (!ambiguous.has(base.name) && equipmentBase(base));
    if (!shown) return [];
    // Variant selectors and granted skills may exist only in the compatibility text.
    const preserveLegacy = legacy && (base.missing_implicits || !base.implicits?.length
      || legacy.implicits.some(line => /\{variant:|Grants Skill:/i.test(line)));
    return [{ ...shown, id: base.id, itemClass: base.item_class, displayNames: base.display_names,
      implicits: preserveLegacy ? legacy.implicits : base.implicits ?? shown.implicits,
      dropLevel: base.drop_level, missingImplicits: base.missing_implicits,
      tags: [...new Set(['default', ...base.tags])], domain: String(base.mod_domain) }];
  }).sort((a, b) => a.itemClass.localeCompare(b.itemClass) || a.level - b.level || a.name.localeCompare(b.name));
  const textById = new Map(display.mods.map(mod => [mod.id.slice(mod.id.indexOf(':') + 1), mod]));
  let missingMods = 0;
  const mods = game.mods.flatMap(mod => {
    const desecrated = mod.domain === 28 && mod.id.startsWith('AbyssMod');
    const targetDomain = desecrated ? '1' : String(mod.domain);
    if (!bases.some(base => base.domain === targetDomain
      && (mod.spawn_weights.find(({ tag }) => base.tags.includes(tag))?.weight ?? 0) > 0)) return [];
    // The tier selector shows the maximum, whereas the new draft starts at
    // the actual midpoint supplied by the backend, including unit conversion.
    const shown = mod.lines?.length && mod.lines.length === mod.roll_lines?.length
      ? { lines: mod.roll_lines.map(line => line.replace(/\(-?\d+(?:\.\d+)?-(-?\d+(?:\.\d+)?)\)/g, '$1')),
        roll_lines: mod.roll_lines, stats: [], nativeMidpoint: mod.lines, rollSteps: mod.roll_steps }
      : textById.get(mod.id);
    if (!shown?.roll_lines || shown.roll_lines.length !== shown.lines.length) { missingMods++; return []; }
    return [{ ...shown, id: mod.id, group: mod.group, kind: mod.kind, level: mod.level, desecrated,
      domain: String(mod.domain), weights: mod.spawn_weights.map(({ tag, weight }) => [tag, weight] as [string, number]) }];
  });
  return { bases, mods, missingMods };
}

/** Seed only. The backend ItemDraft writer canonicalizes this before any storage or comparison. */
export function baseDraftText(base: TradeBase, rarity: 'NORMAL' | 'MAGIC' | 'RARE', itemLevel: number, quality: number): string {
  if (rarity === 'RARE' && base.affix_limit === 1) throw new Error('invalid-rarity');
  if (!Number.isInteger(itemLevel) || itemLevel < 1 || itemLevel > 100
    || !Number.isInteger(quality) || quality < 0 || quality > 20) throw new Error('invalid-draft');
  return [`Rarity: ${rarity}`, ...(rarity === 'RARE' ? [base.name] : []), base.name,
    `Item Level: ${itemLevel}`, `Quality: ${quality}`,
    ...(base.requirement_known === false ? [] : [`LevelReq: ${base.level}`]),
    ...(base.radius ? [`Radius: ${base.radius}`] : []),
    `Implicits: ${base.implicits.length}`, ...base.implicits].join('\n');
}
