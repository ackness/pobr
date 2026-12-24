import { bindT, lookup, slotLabel, type Lang, type UiKey } from './i18n';

/** `[Curse|Curses]` -> `Curses`, `[Curse]` -> `Curse`: the engine keeps the game's reference markup in diagnostics. */
export function stripReferenceMarkup(text: string): string {
  return text.replace(/\[([^[\]|]*)(?:\|([^[\]]*))?\]/g, (_, key: string, label?: string) => label ?? key);
}

export interface UnsupportedLine { source: string | null; text: string }

const WEAPON_CLASS_KEYS: Readonly<Record<string, UiKey>> = {
  'One Hand Sword': 'trade.category.weapon.onesword',
  'Two Hand Sword': 'diagnostics.weaponClass.twosword',
  'One Hand Mace': 'trade.category.weapon.onemace',
  'Two Hand Mace': 'trade.category.weapon.twomace',
  'One Hand Axe': 'trade.category.weapon.oneaxe',
  'Two Hand Axe': 'diagnostics.weaponClass.twoaxe',
  Warstaff: 'trade.category.weapon.warstaff',
  Staff: 'trade.category.weapon.staff',
  Spear: 'trade.category.weapon.spear',
  Dagger: 'trade.category.weapon.dagger',
  Claw: 'trade.category.weapon.claw',
  Flail: 'trade.category.weapon.flail',
  Bow: 'trade.category.weapon.bow',
  Crossbow: 'trade.category.weapon.crossbow',
  Wand: 'trade.category.weapon.wand',
  Sceptre: 'trade.category.weapon.sceptre',
  Talisman: 'trade.category.weapon.talisman',
  TowerShield: 'trade.category.armour.shield',
  CrestShield: 'trade.category.armour.shield',
  Targe: 'trade.category.armour.shield',
  Buckler: 'trade.category.armour.buckler',
};

function localizeWeaponList(raw: string, lang: Lang): string {
  const tt = bindT(lang);
  const sep = tt('format.listSeparator');
  const labels = raw.split(',').map((part) => {
    const cls = part.trim();
    const key = WEAPON_CLASS_KEYS[cls];
    return key ? tt(key) : cls;
  });
  return [...new Set(labels)].join(sep);
}

/**
 * Split an `unsupported_modifiers` entry into a readable source and the line.
 * Prefixes the engine emits: `Tree:<node>: ` (passive node), `Config: `, and `Squire:<skillId>: `.
 * Anything else is shown as is, only without the reference markup. Callers keep `raw` for faithful diagnostics.
 */
export function unsupportedLine(
  raw: string,
  lang: Lang,
  skillName?: (id: string) => string,
): UnsupportedLine {
  const tt = bindT(lang);
  const tree = /^Tree:(\d+): ([\s\S]*)$/.exec(raw);
  if (tree) {
    const invalid = /^invalid timeless jewel choice at socket (\d+)$/.exec(tree[2]);
    return {
      source: tt('diagnostics.passive', { node: tree[1] }),
      text: invalid ? tt('diagnostics.timelessInvalid', { socket: invalid[1] })
        : tree[2] === 'missing timeless jewel seed data' ? tt('diagnostics.timelessSeed') : stripReferenceMarkup(tree[2]),
    };
  }
  const squireNone = /^Squire:([A-Za-z0-9_]+): no compatible weapon equipped \(requires \[([^\]]+)\]\)$/.exec(raw);
  if (squireNone) {
    const skill = skillName ? skillName(squireNone[1]) : squireNone[1];
    return {
      source: tt('diagnostics.squire'),
      text: tt('diagnostics.squireNoWeapon', { skill, required: localizeWeaponList(squireNone[2], lang) }),
    };
  }
  const squireBad = /^Squire:([A-Za-z0-9_]+): equipped weapon \[([^\]]+)\] is incompatible with skill weapon restrictions \[([^\]]+)\]$/.exec(raw);
  if (squireBad) {
    const skill = skillName ? skillName(squireBad[1]) : squireBad[1];
    return {
      source: tt('diagnostics.squire'),
      text: tt('diagnostics.squireIncompatibleWeapon', {
        skill,
        equipped: localizeWeaponList(squireBad[2], lang),
        required: localizeWeaponList(squireBad[3], lang),
      }),
    };
  }
  const trap = /^Weapon (weapon[12]): unsupported weapon flag TrapTool; generic weapon classification and UsingTrapTool conditions remain available$/.exec(raw);
  if (trap && lang !== 'en-US') return { source: slotLabel(lang, trap[1]), text: tt('diagnostics.trapTool') };
  if (lang !== 'en-US' && raw === 'HeraldOfChayulaPlayer: Explosion damage requires an explicit amount of Decay consumed (heraldOfChayulaDecayConsumed)') {
    return { source: null, text: tt('diagnostics.heraldDecay') };
  }
  const config = /^Config: ([\s\S]*)$/.exec(raw);
  if (config) return { source: tt('diagnostics.setup'), text: stripReferenceMarkup(config[1]) };
  return { source: null, text: stripReferenceMarkup(raw) };
}

/** Short label for a stat-rejection `reason` code, or null when the code is not one the engine is known to emit. */
export function ledgerReasonLabel(reason: string, lang: Lang): string | null {
  const entry = /^([a-z_-]+)(?::[\s\S]*)?(?: \(part of the entry\))?$/.exec(reason);
  const label = entry && lookup(lang, 'rejectionReason', entry[1]);
  if (!label) return null;
  return reason.endsWith('(part of the entry)') ? bindT(lang)('diagnostics.wholeEntrySkipped', { label }) : label;
}

const SKILL_OWNER = /^(?:gem|buff|curse|debuff|minion|support|skill|trigger)\.([A-Za-z0-9_]+)/;

/** The skill id inside a stat owner such as `curse.TemporalChainsPlayer` or `gem.X.q20`; null for other owners. */
export function ownerSkillId(owner: string): string | null {
  return SKILL_OWNER.exec(owner)?.[1] ?? null;
}

/** Owner as `Skill name`, or the raw owner when it names no skill. */
export function ownerLabel(owner: string, skillName: (id: string) => string): string {
  const id = ownerSkillId(owner);
  return id ? skillName(id) : owner;
}

/** Exact reasons and whole engine templates. Unknown reasons remain available in Details. */
export function plainModifierReason(reason: string, lang: Lang, conditions: Readonly<Record<string, string>> = {}): string | null {
  const tt = bindT(lang);
  const exact = lookup(lang, 'modifierReason', reason);
  if (exact) return exact;
  const condition = /^(?:Condition (\w+) not met|needs (\w+))$/.exec(reason);
  if (condition) {
    const id = condition[1] ?? condition[2];
    const known: Record<string, string> = {
      LowLife: tt('diagnostics.lowLife'), Combat: tt('condition.combat'),
      Buffs: tt('condition.buffs'), Effective: tt('diagnostics.enemyConditions'),
      EnemyPoisoned: tt('condition.enemyPoisoned'), EnemyChilled: tt('diagnostics.enemyChilled'),
      AncestralBoost: tt('condition.ancestralBoost'), Attack: tt('diagnostics.attackSkill'),
    };
    const label = known[id] ?? conditions[id];
    return label ? tt('diagnostics.unmetCondition', { condition: label }) : null;
  }
  if (/^SkillType \w+(?: · SkillType \w+)*$/.test(reason)) return tt('diagnostics.skillType');
  if (/^another OVERRIDE of \S+ wins$/.test(reason)) return tt('diagnostics.override');
  if (/^only the strongest \S+ counts, and another is stronger$/.test(reason)) return tt('diagnostics.strongest');
  if (/^no query counted it: the quer(?:y|ies) of \S+ ask in another context than the main skill's$/.test(reason)) return tt('diagnostics.otherSkill');
  if (/^\S+ is read as [A-Z, ]+ only, not as [A-Z]+$/.test(reason)) return tt('diagnostics.stacking');
  if (/^given to the minions; no minion's calculation reads .+$/.test(reason)) return tt('diagnostics.unusedByMinions');
  if (/^rule \S+ recognises it and stores nothing$/.test(reason) || reason === 'a rule recognises it and stores nothing') return tt('diagnostics.unstored');
  if (/^registered as (?:having no effect on any output|changing nothing a calculation reports \(.+\))$/.test(reason)) return tt('diagnostics.noEffect');
  return ledgerReasonLabel(reason, lang);
}
