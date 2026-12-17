import type { ImportWarningJson, ImportWarningKind } from '../api/types';
import { t, type Lang, type UiKey } from './i18n';

const IMPORT_PREFIX = '[import] ';
const SKIPPED_ITEM_PREFIX = 'Skipped item in ';

const EXACT_IMPORT_NOTES: Readonly<Record<string, UiKey>> = {
  'Check the main skill, combat configuration and resistance penalty before comparing upgrades.': 'importNotes.checkSetup',
  'Shaman-only rune bonuses were not applied.': 'importNotes.shamanRunes',
  'WeGame does not provide skill weapon-set bindings. Assign them on the Skills page.': 'importNotes.weaponSets',
  'WeGame does not report which multi-choice campaign quest rewards were chosen. Select them on the Config page.': 'importNotes.choiceQuests',
  'WeGame does not provide Summon Squire\'s equipment. Equip Squire gear on the Items page.': 'importNotes.squireEquipment',
  'WeGame does not export Megalomaniac jewel notables. Add its allocated notables manually on the Passive Tree page.': 'importNotes.megalomaniacMods',
  'WeGame does not export Timeless Jewel conquered notables. Select the conquered notables on the Passive Tree page.': 'importNotes.timelessJewel',
  'Equipment-socketed jewels require manual review.': 'importNotes.equipmentJewels',
  'Planner inventory entries are hints only; equipment, flasks and jewels remain empty. Character level defaults to 1. Gem level/quality default to 1/0 unless an exact Level hint is present. Level intervals and custom text are preserved for export, not evaluated. Choose a class if no ascendancy is specified.': 'importNotes.plannerHints',
  '.build has no jewel body (only socket allocations) -- add jewels manually on the passive tree page': 'importNotes.buildJewels',
};

const BUILD_SKIPPED = /^skipped: (\d+) unknown passives, (\d+) unknown gems$/;

const PREFIXED_IMPORT_NOTES: ReadonlyArray<readonly [prefix: string, key: UiKey]> = [
  ['Unknown or ambiguous gem: ', 'importNotes.unknownGem'],
  ['Missing gem level; using level 1: ', 'importNotes.missingGemLevel'],
  ['Inactive passive specialisation omitted: ', 'importNotes.inactiveSpecialisation'],
  ['Unknown passive node: ', 'importNotes.unknownPassiveNode'],
  ['Equipment slot omitted: ', 'importNotes.equipmentSlotOmitted'],
  ['Unknown jewel socket: ', 'importNotes.unknownJewelSocket'],
  ['Ambiguous item base: ', 'importNotes.ambiguousItemBase'],
  [SKIPPED_ITEM_PREFIX, 'importNotes.skippedItem'],
];

function formatStructuredWarning(warning: ImportWarningJson, lang: Lang): string {
  if (lang === 'en-US') return warning.message;
  const kind: ImportWarningKind = warning.kind;
  switch (kind) {
    case 'check_setup': return t(lang, 'importNotes.checkSetup');
    case 'shaman_bond_omitted': return t(lang, 'importNotes.shamanRunes');
    case 'weapon_set_bindings': return t(lang, 'importNotes.weaponSets');
    case 'choice_quests_omitted': return t(lang, 'importNotes.choiceQuests');
    case 'squire_equipment_omitted': return t(lang, 'importNotes.squireEquipment');
    case 'megalomaniac_mods_omitted': return t(lang, 'importNotes.megalomaniacMods');
    case 'timeless_jewel_review': return t(lang, 'importNotes.timelessJewel');
    case 'equipment_jewels_review': return t(lang, 'importNotes.equipmentJewels');
    case 'unknown_gem': return t(lang, 'importNotes.unknownGem', { value: warning.target ?? '' });
    case 'missing_gem_level': return t(lang, 'importNotes.missingGemLevel', { value: warning.target ?? '' });
    case 'inactive_specialisation_omitted': return t(lang, 'importNotes.inactiveSpecialisation', { value: warning.target ?? '' });
    case 'unknown_passive_node': return t(lang, 'importNotes.unknownPassiveNode', { value: warning.target ?? '' });
    case 'equipment_slot_omitted': return t(lang, 'importNotes.equipmentSlotOmitted', { value: warning.target ?? '' });
    case 'unknown_jewel_socket': return t(lang, 'importNotes.unknownJewelSocket', { value: warning.target ?? '' });
    case 'ambiguous_item_base': return t(lang, 'importNotes.ambiguousItemBase', { value: warning.target ?? '' });
    case 'skipped_item': {
      const value = warning.message.startsWith(SKIPPED_ITEM_PREFIX)
        ? warning.message.slice(SKIPPED_ITEM_PREFIX.length)
        : warning.target ? `${warning.target}: ${warning.message}` : warning.message;
      return t(lang, 'importNotes.skippedItem', { value });
    }
    default: return warning.message;
  }
}

/** Format structured decode-time import warnings (`BuildJson.import_warnings`) for display. */
export function formatImportWarnings(warnings: readonly ImportWarningJson[] | undefined, lang: Lang): string[] {
  if (!warnings || warnings.length === 0) return [];
  return warnings.map(warning => formatStructuredWarning(warning, lang));
}

/** Translate known `[import]` diagnostic lines emitted by WeGame, planner and `.build` decoding for display in non-English UI. */
export function extractLocalizedImportNotes(notes: string, lang: Lang): string[] {
  if (lang === 'en-US' || !notes.trim()) return [];
  const translated: string[] = [];
  for (const rawLine of notes.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line.startsWith(IMPORT_PREFIX)) continue;
    const message = line.slice(IMPORT_PREFIX.length);
    if (Object.hasOwn(EXACT_IMPORT_NOTES, message)) {
      translated.push(t(lang, EXACT_IMPORT_NOTES[message]));
      continue;
    }
    const skipped = message.match(BUILD_SKIPPED);
    if (skipped) {
      translated.push(t(lang, 'importNotes.buildSkipped', { passives: skipped[1], gems: skipped[2] }));
      continue;
    }
    const prefixed = PREFIXED_IMPORT_NOTES.find(([prefix]) => message.startsWith(prefix));
    if (prefixed) {
      translated.push(t(lang, prefixed[1], { value: message.slice(prefixed[0].length) }));
    }
  }
  return translated;
}
