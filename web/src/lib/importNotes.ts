import { t, type Lang, type UiKey } from './i18n';

const IMPORT_PREFIX = '[import] ';

const EXACT_IMPORT_NOTES: Readonly<Record<string, UiKey>> = {
  'Check the main skill, combat configuration and resistance penalty before comparing upgrades.': 'importNotes.checkSetup',
  'Shaman-only rune bonuses were not applied.': 'importNotes.shamanRunes',
  'WeGame does not provide skill weapon-set bindings. Assign them on the Skills page.': 'importNotes.weaponSets',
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
];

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
