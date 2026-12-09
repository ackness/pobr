import { localizedName } from './chinese';
import type { GemCatalogEntry } from '../api/types';
import { damageTypeLabel, t, type Lang, type UiKey } from './i18n';
import {
  gemDisplayNameWith,
  isSyntheticSkill,
  markUntranslatedWith,
  normalizeGemName,
  prettySkillId,
  skillDisplayNameWith,
} from './skillDisplayCore.mjs';

export { isSyntheticSkill, prettySkillId, normalizeGemName };

const SKILL_FORM_KEYS = {
  Projectile: 'skills.formProjectile',
  Projectiles: 'skills.formProjectiles',
  Explosion: 'skills.formExplosion',
  Arrow: 'skills.formArrow',
  Impact: 'skills.formImpact',
  Shockwave: 'skills.formShockwave',
  Buff: 'skills.formBuff',
  'Normal Strikes': 'skills.formNormalStrikes',
  'Initial Strike': 'skills.formInitialStrike',
  'Third Strike': 'skills.formThirdStrike',
  'Fourth Strike': 'skills.formFourthStrike',
  'Final Strike': 'skills.formFinalStrike',
  Strike: 'skills.formStrike',
  Pulse: 'skills.formPulse',
  'Final Pulse': 'skills.formFinalPulse',
  'Poison Cloud': 'skills.formPoisonCloud',
  Bolt: 'skills.formBolt',
  Spear: 'skills.formSpear',
  Base: 'skills.formBase',
  'Ignited Ground': 'skills.formIgnitedGround',
  Slam: 'skills.formSlam',
  Beam: 'skills.formBeam',
  Fissures: 'skills.formFissures',
  'Damage over Time': 'skills.formDot',
  Wave: 'skills.formWave',
  Aftershock: 'skills.formAftershock',
  Melee: 'skills.formMelee',
  Dash: 'skills.formDash',
  Eruption: 'skills.formEruption',
  Detonation: 'skills.formDetonation',
  Shard: 'skills.formShard',
  Shards: 'skills.formShards',
} as const satisfies Record<string, UiKey>;

const SKILL_FORM_DAMAGE_TYPES = new Set(['Physical', 'Fire', 'Cold', 'Lightning', 'Chaos']);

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
  if (SKILL_FORM_DAMAGE_TYPES.has(label)) return damageTypeLabel(lang, label);
  if (Object.hasOwn(SKILL_FORM_KEYS, label)) return t(lang, SKILL_FORM_KEYS[label as keyof typeof SKILL_FORM_KEYS]);
  const fallback = normalizeGemName(label);
  return catalog.size ? markUntranslated(fallback, fallback, lang) : fallback;
}

/** Resolve secondary skills through the data's gem links, without inventing picker entries. */
export function skillDisplayName(id: string, lang: Lang, byId: ReadonlyMap<string, GemCatalogEntry>, originalName?: string): string {
  return skillDisplayNameWith(id, lang, byId, localizedName, t, originalName);
}
