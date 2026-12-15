// Pure ESM gem and skill display-name formatters shared between the React UI
// (`lib/skillNames.ts`) and Node-only audits (`web/scripts/display-audit.mjs`).

const SOURCE_LANG = 'en-US';

/** Groups the build decoder synthesizes from PoB (not gems), so the gem catalog never has them. */
export const SYNTHETIC_SKILL_LABELS = {
  ThornsPlayer: 'skill.synthetic.ThornsPlayer',
  EnemyExplode: 'skill.synthetic.EnemyExplode',
};

export function isSyntheticSkill(id) {
  return Object.hasOwn(SYNTHETIC_SKILL_LABELS, id);
}

export function prettySkillId(id) {
  return id.replace(/Player(Two)?$/, '').replace(/^Support/, '').replace(/([a-z0-9])([A-Z])/g, '$1 $2');
}

/** One space before a gem tier, including names imported without the space. */
export function normalizeGemName(name) {
  return name.replace(/\s*([IVX]+)$/, (match, tier, offset) => (offset > 0 ? ` ${tier}` : match));
}

export function markUntranslatedWith(name, original, lang, uiText) {
  return lang !== SOURCE_LANG && name === original && /[A-Za-z]/.test(original)
    ? uiText(lang, 'skills.untranslated', { name }) : name;
}

export function gemDisplayNameWith(entry, lang, localizeName, uiText) {
  const name = localizeName(lang, entry.name, entry.name_zh_cn, entry.name_zh_tw);
  // Companion and Spectre names reserve a suffix for the chosen monster.
  // Generic gem labels omit it; the minion controls show the monster's name.
  const cleaned = normalizeGemName(name.replace(/[:：]\s*\{0\}$/, '').trim());
  return markUntranslatedWith(cleaned, normalizeGemName(entry.name.replace(/[:：]\s*\{0\}$/, '').trim()), lang, uiText);
}

/** Resolve secondary skills through the data's gem links, without inventing picker entries. */
export function skillDisplayNameWith(id, lang, byId, localizeName, uiText, originalName) {
  const primary = byId.get(id);
  if (primary) return gemDisplayNameWith(primary, lang, localizeName, uiText);
  if (lang !== SOURCE_LANG) {
    // Shared effects (such as Buried Blade) can come from several gems.
    // Prefer their own active-skill name to the first parent's label.
    let fallback;
    for (const gem of byId.values()) {
      const index = gem.additional_skill_ids?.indexOf(id) ?? -1;
      if (index < 0) continue;
      const effect = gem.effect_forms?.find(entry => entry.skill_id === id);
      if (effect) {
        const name = localizeName(lang, '', effect.name_zh_cn, effect.name_zh_tw);
        if (name) return name;
      }
      fallback ??= { gem, index };
    }
    if (fallback) {
      const { gem, index } = fallback;
      const kind = uiText(lang, id.startsWith('Triggered') ? 'skills.triggeredEffect' : 'skills.additionalEffect');
      const detail = gem.additional_skill_ids.length > 1 ? `${kind} ${index + 1}` : kind;
      return uiText(lang, 'format.parenthetical', {
        label: gemDisplayNameWith(gem, lang, localizeName, uiText),
        detail,
      });
    }
  }
  if (isSyntheticSkill(id)) return uiText(lang, SYNTHETIC_SKILL_LABELS[id]);
  // Historical names are display metadata. Never route a retired effect
  // through the current gem occupying its base, or through the picker.
  const history = new Set();
  for (const gem of byId.values()) {
    if (!gem.legacy_names || !Object.hasOwn(gem.legacy_names, id)) continue;
    const [english, cn, tw] = gem.legacy_names[id];
    const name = localizeName(lang, english, cn, tw);
    history.add(markUntranslatedWith(normalizeGemName(name), normalizeGemName(english), lang, uiText));
  }
  if (history.size === 1) return uiText(lang, 'format.parenthetical', {
    label: [...history][0], detail: uiText(lang, 'skills.legacyGem'),
  });
  const fallback = normalizeGemName(originalName || prettySkillId(id));
  // The empty catalog is also the loading state. Keep the original name until we can check it.
  return byId.size ? markUntranslatedWith(fallback, fallback, lang, uiText) : fallback;
}
