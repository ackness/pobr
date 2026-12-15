import { localizedName } from './chinese';
import type { GemCatalogEntry } from '../api/types';
import { damageTypeLabel, messages, t, type Lang, type UiKey } from './i18n';
import {
  gemDisplayNameWith,
  isSyntheticSkill,
  markUntranslatedWith,
  normalizeGemName,
  prettySkillId,
  skillDisplayNameWith,
} from './skillDisplayCore.mjs';

export { isSyntheticSkill, prettySkillId, normalizeGemName };

// Exact stat-set labels for generic and confirmed skill sections.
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
  Ambushing: 'skills.formAmbushing',
  Ammunition: 'skills.formAmmunition',
  Annihilation: 'skills.formAnnihilation',
  Anvil: 'skills.formAnvil',
  'Arcing Bolt': 'skills.formArcingBolt',
  'Area of Effect': 'skills.formAreaOfEffect',
  Artillery: 'skills.formArtillery',
  Ballista: 'skills.formBallista',
  Banners: 'skills.formBanners',
  Bells: 'skills.formBells',
  Blades: 'skills.formBlades',
  'Blood Explosion': 'skills.formBloodExplosion',
  'Blood Ground': 'skills.formBloodGround',
  'Blood Wave': 'skills.formBloodWave',
  'Blood Waves': 'skills.formBloodWaves',
  'Blood-Enhanced': 'skills.formBloodEnhanced',
  Bolts: 'skills.formBolts',
  'Bone Shrapnel Explosion': 'skills.formBoneShrapnelExplosion',
  Brambles: 'skills.formBrambles',
  'Catalysing Discharge': 'skills.formCatalysingDischarge',
  Charge: 'skills.formCharge',
  'Charged Blades': 'skills.formChargedBlades',
  'Chilled Ground': 'skills.formChilledGround',
  'Cold Surge': 'skills.formColdSurge',
  'Cold-Infused': 'skills.formColdInfused',
  Collision: 'skills.formCollision',
  Combust: 'skills.formCombust',
  Command: 'skills.formCommand',
  'Compose Requiem': 'skills.formComposeRequiem',
  Core: 'skills.formCore',
  'Corrupted Cry': 'skills.formCorruptedCry',
  'Crash Lightning': 'skills.formCrashLightning',
  'Crushing Vacuum': 'skills.formCrushingVacuum',
  Crystal: 'skills.formCrystal',
  'Dark Consequences': 'skills.formDarkConsequences',
  Drill: 'skills.formDrill',
  Embers: 'skills.formEmbers',
  'Embrace The Fall': 'skills.formEmbraceTheFall',
  Empowered: 'skills.formEmpowered',
  'Enhanced Blades': 'skills.formEnhancedBlades',
  Enraged: 'skills.formEnraged',
  'Explosive Demise': 'skills.formExplosiveDemise',
  'Falling Blade': 'skills.formFallingBlade',
  'Fast Strikes': 'skills.formFastStrikes',
  'Fiery Explosion': 'skills.formFieryExplosion',
  'Fiery Reclamation': 'skills.formFieryReclamation',
  'Final Burst': 'skills.formFinalBurst',
  'Fire Spell on Melee Hit': 'skills.formFireSpellOnMeleeHit',
  'Fire Surge': 'skills.formFireSurge',
  'Fire-Infused': 'skills.formFireInfused',
  Firebolts: 'skills.formFirebolts',
  'First Slam': 'skills.formFirstSlam',
  Flare: 'skills.formFlare',
  Flask: 'skills.formFlask',
  Footsteps: 'skills.formFootsteps',
  'Forge Slam': 'skills.formForgeSlam',
  'Fragment Self': 'skills.formFragmentSelf',
  'Frenzy-Charged': 'skills.formFrenzyCharged',
  'Gale Force': 'skills.formGaleForce',
  'Gas Cloud': 'skills.formGasCloud',
  'Gas Explosion': 'skills.formGasExplosion',
  'Grim Resurrection': 'skills.formGrimResurrection',
  'Grisly Pyre': 'skills.formGrislyPyre',
  Hailstorm: 'skills.formHailstorm',
  Hands: 'skills.formHands',
  Hidden: 'skills.formHidden',
  'Ice Bolts': 'skills.formIceBolts',
  'Ice Burst': 'skills.formIceBurst',
  'Ice Chunk': 'skills.formIceChunk',
  'Icy Blast': 'skills.formIcyBlast',
  'Icy Wave': 'skills.formIcyWave',
  Ignite: 'skills.formIgnite',
  Illusion: 'skills.formIllusion',
  Implosion: 'skills.formImplosion',
  'Improved Bolt': 'skills.formImprovedBolt',
  'Jagged Ground Eruption': 'skills.formJaggedGroundEruption',
  'Large Meteor': 'skills.formLargeMeteor',
  'Large Squall': 'skills.formLargeSquall',
  'Large Star': 'skills.formLargeStar',
  'Lightning Bolts': 'skills.formLightningBolts',
  'Lightning Surge': 'skills.formLightningSurge',
  'Lightning-Charged': 'skills.formLightningCharged',
  'Lightning-Infused': 'skills.formLightningInfused',
  'Lodged Spear': 'skills.formLodgedSpear',
  'Magma Spray': 'skills.formMagmaSpray',
  'Manifest Rune': 'skills.formManifestRune',
  Mark: 'skills.formMark',
  Meteor: 'skills.formMeteor',
  'Mini Grenades': 'skills.formMiniGrenades',
  'Minion Info': 'skills.formMinionInfo',
  Mirage: 'skills.formMirage',
  Moonbeam: 'skills.formMoonbeam',
  Mushroom: 'skills.formMushroom',
  "Nature's Exchange": 'skills.formNaturesExchange',
  'Normal Dash': 'skills.formNormalDash',
  Nova: 'skills.formNova',
  'Oil Ground': 'skills.formOilGround',
  Orb: 'skills.formOrb',
  'Perfect Dash': 'skills.formPerfectDash',
  Pillars: 'skills.formPillars',
  'Plague Burst': 'skills.formPlagueBurst',
  'Poison Burst': 'skills.formPoisonBurst',
  "Predator's Mark": 'skills.formPredatorsMark',
  'Primary Explosion': 'skills.formPrimaryExplosion',
  'Primary Grenade': 'skills.formPrimaryGrenade',
  'Profane Decay': 'skills.formProfaneDecay',
  'Projectile Damage': 'skills.formProjectileDamage',
  Pustules: 'skills.formPustules',
  'Readied Spin': 'skills.formReadiedSpin',
  'Repulsion Wave': 'skills.formRepulsionWave',
  Rune: 'skills.formRune',
  'Runic Shockwave': 'skills.formRunicShockwave',
  'Sand Disk': 'skills.formSandDisk',
  'Sand Disks': 'skills.formSandDisks',
  'Sand-Enhanced': 'skills.formSandEnhanced',
  'Second Slam': 'skills.formSecondSlam',
  Serpent: 'skills.formSerpent',
  'Shield Wave': 'skills.formShieldWave',
  Shrapnel: 'skills.formShrapnel',
  'Small Explosions': 'skills.formSmallExplosions',
  'Small Meteor': 'skills.formSmallMeteor',
  'Small Squall': 'skills.formSmallSquall',
  'Small Star': 'skills.formSmallStar',
  Spirits: 'skills.formSpirits',
  Stab: 'skills.formStab',
  Standard: 'skills.formStandard',
  'Star Fall': 'skills.formStarFall',
  Stealth: 'skills.formStealth',
  Storm: 'skills.formStorm',
  Stormshroud: 'skills.formStormshroud',
  Strikes: 'skills.formStrikes',
  'Summon Wolf': 'skills.formSummonWolf',
  Swing: 'skills.formSwing',
  'Tempest Shockwave': 'skills.formTempestShockwave',
  Tendrils: 'skills.formTendrils',
  Throw: 'skills.formThrow',
  Thrust: 'skills.formThrust',
  Totem: 'skills.formTotem',
  'Toxic Bloom': 'skills.formToxicBloom',
  Trap: 'skills.formTrap',
  'Twisted Pact': 'skills.formTwistedPact',
  'Verisium-Infused': 'skills.formVerisiumInfused',
  Vines: 'skills.formVines',
  'Volatile Ice': 'skills.formVolatileIce',
  'Volatile Sparks': 'skills.formVolatileSparks',
  'Volcanic Steps': 'skills.formVolcanicSteps',
  'Voltaic Fulmination': 'skills.formVoltaicFulmination',
  'Vs Armour Broken': 'skills.formVsArmourBroken',
  'Vs Dazed': 'skills.formVsDazed',
  'Vs Frozen': 'skills.formVsFrozen',
  Wall: 'skills.formWall',
  Warcry: 'skills.formWarcry',
  Whirlwind: 'skills.formWhirlwind',
} as const satisfies Record<string, UiKey>;

const SKILL_FORM_DAMAGE_TYPES = new Set(['Physical', 'Fire', 'Cold', 'Lightning', 'Chaos']);

export function gemDisplayName(entry: GemCatalogEntry, lang: Lang): string {
  return gemDisplayNameWith(entry, lang, localizedName, t);
}

export function markUntranslated(name: string, original: string, lang: Lang): string {
  return markUntranslatedWith(name, original, lang, t);
}

// A secondary effect can be granted by several gems. Resolve a real section
// through its own effect or a matching parent title, only on agreement.
function linkedFormName(label: string, id: string, lang: Lang, catalog: ReadonlyMap<string, GemCatalogEntry>): string | undefined {
  const names = new Set<string>();
  const matching = /^(Malignant Growth) \(\[Matching\|([SA])\]\)$/.exec(label);
  const untiered = (title: string) => normalizeGemName(title).replace(/ [IVX]+$/, '');
  for (const gem of catalog.values()) {
    const form = gem.effect_forms?.find(effect => effect.skill_id === id
      && effect.stat_sets.some(section => section.id === id && section.label === label));
    if (!form) continue;
    if (matching) {
      const base = [...catalog.values()].filter(entry => entry.name === matching[1]);
      if (base.length !== 1) return;
      const title = localizedName(lang, '', base[0].name_zh_cn, base[0].name_zh_tw);
      if (!title || title === matching[1]) return;
      const detail = messages(lang, 'gemTag')[matching[2] === 'S' ? 'Spell' : 'Attack'];
      return t(lang, 'format.parenthetical', { label: title, detail });
    }
    if (form.effect_name === label) {
      const name = localizedName(lang, '', form.name_zh_cn, form.name_zh_tw);
      if (name && name !== label) names.add(name);
    } else if (untiered(gem.name).toLowerCase() === label.toLowerCase()) {
      const parent = localizedName(lang, '', gem.name_zh_cn, gem.name_zh_tw);
      if (parent && parent !== gem.name) names.add(untiered(parent));
    }
  }
  return names.size === 1 ? [...names][0] : undefined;
}

/** Forms share the gem/effect resolver before falling back to the original label. */
export function skillFormName(label: string, id: string, lang: Lang, catalog: ReadonlyMap<string, GemCatalogEntry>): string {
  if (lang === 'en-US') return normalizeGemName(label);
  const primary = catalog.get(id);
  if (primary && (label.toLowerCase() === primary.name.toLowerCase() || label === prettySkillId(id))) {
    return gemDisplayName(primary, lang);
  }
  const named = [...new Set([...catalog.values()].filter(gem => label === gem.name).map(gem => gemDisplayName(gem, lang)))];
  if (named.length === 1) return named[0];
  if (named.length === 0) {
    if (SKILL_FORM_DAMAGE_TYPES.has(label)) return damageTypeLabel(lang, label);
    if (Object.hasOwn(SKILL_FORM_KEYS, label)) return t(lang, SKILL_FORM_KEYS[label as keyof typeof SKILL_FORM_KEYS]);
  }
  const linked = linkedFormName(label, id, lang, catalog);
  if (linked) return linked;
  const fallback = normalizeGemName(label);
  return catalog.size ? markUntranslated(fallback, fallback, lang) : fallback;
}

/** Resolve secondary skills through the data's gem links, without inventing picker entries. */
export function skillDisplayName(id: string, lang: Lang, byId: ReadonlyMap<string, GemCatalogEntry>, originalName?: string): string {
  return skillDisplayNameWith(id, lang, byId, localizedName, t, originalName);
}
