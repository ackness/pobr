/** Official PoE2 trade2 stat mappings and realm target resolution for unique jewel search.
 *
 * Provenance: stat IDs verified against official `/api/trade2/data/stats` snapshots
 * (cross-checked against active 1.0 client facts in `base/jewel_tables.json`,
 * `base/passive_tree.json`, `base/mods.json`, and `overlay/uniques.json`).
 */

import type { TradeRealm } from './trade';
import { normalizeTradeLine } from './trade';

export type UniqueJewelMode =
  | 'megalomaniac'
  | 'pale_sovereign'
  | 'heart_of_the_well'
  | 'against_the_darkness';

export type JewelSearchMode = 'base' | 'radius' | UniqueJewelMode;

export const MEGALOMANIAC_STAT_PREFIX = 'enchant.stat_2954116742';
export const FROM_NOTHING_STAT_PREFIX = 'explicit.stat_2422708892';

/** Official trade2 stat ID prefixes for the 97 `Pale Sovereign's Demand` affinities (`base/jewel_tables.json`). */
export const AFFINITY_TIER_STAT_PREFIX: Readonly<Record<string, string>> = {
  Lesser: 'explicit.stat_1867001943',
  Medium: 'explicit.stat_3850797892',
  Greater: 'explicit.stat_2541588780',
};

export interface UniqueJewelMeta {
  mode: UniqueJewelMode;
  englishName: string;
  englishBase: 'Diamond' | 'Time-Lost Diamond';
  defaultCountMin: number;
}

export const UNIQUE_JEWEL_META: Readonly<Record<UniqueJewelMode, UniqueJewelMeta>> = {
  megalomaniac: {
    mode: 'megalomaniac',
    englishName: 'Megalomaniac',
    englishBase: 'Diamond',
    defaultCountMin: 2,
  },
  pale_sovereign: {
    mode: 'pale_sovereign',
    englishName: "Pale Sovereign's Demand",
    englishBase: 'Diamond',
    defaultCountMin: 2,
  },
  heart_of_the_well: {
    mode: 'heart_of_the_well',
    englishName: 'Heart of the Well',
    englishBase: 'Diamond',
    defaultCountMin: 2,
  },
  against_the_darkness: {
    mode: 'against_the_darkness',
    englishName: 'Against the Darkness',
    englishBase: 'Time-Lost Diamond',
    defaultCountMin: 2,
  },
};

export function affinityTradeStatId(tier: string, key: number): string | null {
  const prefix = AFFINITY_TIER_STAT_PREFIX[tier];
  return prefix ? `${prefix}|${key}` : null;
}

export function megalomaniacTradeStatId(skillId: number): string {
  return `${MEGALOMANIAC_STAT_PREFIX}|${skillId}`;
}

/** Normalized mod skeleton -> official PoE2 trade2 explicit stat ID for all 68 spawnable `Heart of the Well` mods. */
export const HEART_OF_THE_WELL_STATS: Readonly<Record<string, { id: string; inverted?: boolean }>> = {
  '#% chance for Lightning Damage with Hits to be Lucky': { id: 'explicit.stat_2466011626' },
  '#% chance for Trigger skills to refund half of Energy Spent': { id: 'explicit.stat_599320227' },
  '#% chance to Aggravate Bleeding on targets you Hit with Attacks': { id: 'explicit.stat_2705185939' },
  '#% chance when a Charm is used to use another Charm without consuming Charges': { id: 'explicit.stat_1949851472' },
  '#% increased Armour from Equipped Body Armour': { id: 'explicit.stat_1015576579' },
  '#% increased Attack Speed': { id: 'explicit.stat_681332047' },
  '#% increased Attack Speed while a Rare or Unique Enemy is in your Presence': { id: 'explicit.stat_314741699' },
  '#% increased Cast Speed': { id: 'explicit.stat_2891184298' },
  '#% increased Cooldown Recovery Rate': { id: 'explicit.stat_1004011302' },
  '#% increased Critical Damage Bonus': { id: 'explicit.stat_3556824919' },
  '#% increased Critical Hit Chance for Spells': { id: 'explicit.stat_737908626' },
  '#% increased Culling Strike Threshold': { id: 'explicit.stat_2830644599' },
  '#% increased Damage while your Companion is in your Presence': { id: 'explicit.stat_693180608' },
  '#% increased Elemental Ailment Threshold': { id: 'explicit.stat_3544800472' },
  '#% increased Energy Shield from Equipped Body Armour': { id: 'explicit.stat_1195319608' },
  '#% increased Evasion Rating from Equipped Body Armour': { id: 'explicit.stat_3509362078' },
  '#% increased Exposure Effect': { id: 'explicit.stat_2074866941' },
  '#% increased Flask Charges gained': { id: 'explicit.stat_1836676211' },
  '#% increased Flask Effect Duration': { id: 'explicit.stat_3741323227' },
  '#% increased Ice Crystal Life': { id: 'explicit.stat_3274422940' },
  '#% increased Life Regeneration rate': { id: 'explicit.stat_44972811' },
  '#% increased Mana Cost Efficiency': { id: 'explicit.stat_4101445926' },
  '#% increased Mana Regeneration Rate': { id: 'explicit.stat_789117908' },
  '#% increased Mana Regeneration Rate while moving': { id: 'explicit.stat_1327522346' },
  '#% increased Movement Speed': { id: 'explicit.stat_2250533757' },
  '#% increased Skill Effect Duration': { id: 'explicit.stat_3377888098' },
  '#% increased Skill Speed': { id: 'explicit.stat_970213192' },
  '#% increased Stun Buildup': { id: 'explicit.stat_239367161' },
  '#% increased Stun Threshold': { id: 'explicit.stat_680068163' },
  '#% increased chance to inflict Ailments': { id: 'explicit.stat_1772247089' },
  '#% increased speed of Recoup Effects': { id: 'explicit.stat_2363593824' },
  '#% of Damage is taken from Mana before Life': { id: 'explicit.stat_458438597' },
  '#% of Damage taken Recouped as Life': { id: 'explicit.stat_1444556985' },
  '#% of Physical Damage prevented Recouped as Life': { id: 'explicit.stat_1374654984' },
  '#% of Skill Mana Costs Converted to Life Costs': { id: 'explicit.stat_2480498143' },
  '#% reduced Slowing Potency of Debuffs on You': { id: 'explicit.stat_924253255', inverted: true },
  '+#% Surpassing chance to Pierce a target': { id: 'explicit.stat_2321178454' },
  '+#% to Maximum Cold Resistance': { id: 'explicit.stat_3676141501' },
  '+#% to Maximum Fire Resistance': { id: 'explicit.stat_4095671657' },
  '+#% to Maximum Lightning Resistance': { id: 'explicit.stat_1011760251' },
  '+#% to Thorns Critical Hit Chance': { id: 'explicit.stat_2715190555' },
  '+#% to all Maximum Elemental Resistances': { id: 'explicit.stat_1978899297' },
  'Add #% of maximum Energy Shield to your Ailment Threshold': { id: 'explicit.stat_3248607513' },
  'Add #% of maximum Energy Shield to your Stun Threshold': { id: 'explicit.stat_3102607795' },
  'Charms applied to you have #% increased Effect': { id: 'explicit.stat_3480095574' },
  'Damaging Ailments deal damage #% faster': { id: 'explicit.stat_538241406' },
  'Debuffs on you expire #% faster': { id: 'explicit.stat_1238227257' },
  'Gain # Rage on Melee Hit': { id: 'explicit.stat_2709367754' },
  'Gain # Rage when Hit by an Enemy': { id: 'explicit.stat_3292710273' },
  'Gain #% of Damage as Extra Chaos Damage': { id: 'explicit.stat_3398787959' },
  'Gain #% of Damage as Extra Cold Damage': { id: 'explicit.stat_2505884597' },
  'Gain #% of Damage as Extra Fire Damage': { id: 'explicit.stat_3015669065' },
  'Gain #% of Damage as Extra Lightning Damage': { id: 'explicit.stat_3278136794' },
  'Gain Physical Thorns damage equal to #% of Item Armour on Equipped Body Armour': { id: 'explicit.stat_1793740180' },
  'Minions Regenerate #% of maximum Life per second': { id: 'explicit.stat_2479683456' },
  'Minions Revive #% faster': { id: 'explicit.stat_2639966148' },
  'Minions gain #% of their maximum Life as Extra maximum Energy Shield': { id: 'explicit.stat_943702197' },
  'Minions have #% additional Physical Damage Reduction': { id: 'explicit.stat_3119612865' },
  'Minions have #% increased Attack and Cast Speed': { id: 'explicit.stat_3091578504' },
  'Minions have #% increased Critical Hit Chance': { id: 'explicit.stat_491450213' },
  'Minions have +#% to all Elemental Resistances': { id: 'explicit.stat_1423639565' },
  'Recover #% of maximum Life on Kill': { id: 'explicit.stat_2023107756' },
  'Recover #% of maximum Life on Killing a Poisoned Enemy': { id: 'explicit.stat_1781372024' },
  'Recover #% of maximum Mana on Kill': { id: 'explicit.stat_1030153674' },
  'Recover #% of maximum Mana when a Charm is used': { id: 'explicit.stat_4121454694' },
  "Regenerate #% of maximum Life per Second if you've used a Life Flask in the past # seconds": { id: 'explicit.stat_3161573445' },
};

export function heartOfTheWellStatForLine(line: string): { id: string; inverted?: boolean } | undefined {
  const collapsed = line
    .replace(/\{[^}]*\}/g, '')
    .trim()
    .replace(/\(\d+(?:\.\d+)?-\d+(?:\.\d+)?\)/g, '#')
    .replace(/\b\d+(?:\.\d+)?-\d+(?:\.\d+)?\b/g, '#');
  return HEART_OF_THE_WELL_STATS[normalizeTradeLine(collapsed)];
}

export interface AgainstTheDarknessMod {
  id: string;
  nodeType: 'small' | 'notable';
  statId: string;
  /** Roll-range display text (from client `base/mods.json`). */
  rollLine: string;
  /** Representative midpoint line for simulation probing. */
  probeLine: string;
  value: number;
  /** Legacy Standard-only pool entries removed from current league drops. */
  legacy?: boolean;
}

/** All 23 `UniqueJewelRadius*` (`RadiusJewelType ∈ {1, 2}`) mods on `Against the Darkness`. */
export const AGAINST_THE_DARKNESS_MODS: readonly AgainstTheDarknessMod[] = [
  { id: 'UniqueJewelRadiusIncreasedLife', nodeType: 'small', statId: 'explicit.stat_1316656343', rollLine: 'Small Passive Skills in Radius also grant +8 to maximum Life', probeLine: 'Small Passive Skills in Radius also grant +8 to maximum Life', value: 8 },
  { id: 'UniqueJewelRadiusIncreasedMana', nodeType: 'small', statId: 'explicit.stat_1294464552', rollLine: 'Small Passive Skills in Radius also grant +8 to maximum Mana', probeLine: 'Small Passive Skills in Radius also grant +8 to maximum Mana', value: 8 },
  { id: 'UniqueJewelRadiusFireResistance', nodeType: 'small', statId: 'explicit.stat_2948688907', rollLine: 'Small Passive Skills in Radius also grant +(2-4)% to Fire Resistance', probeLine: 'Small Passive Skills in Radius also grant +3% to Fire Resistance', value: 3 },
  { id: 'UniqueJewelRadiusColdResistance', nodeType: 'small', statId: 'explicit.stat_2884937919', rollLine: 'Small Passive Skills in Radius also grant +(2-4)% to Cold Resistance', probeLine: 'Small Passive Skills in Radius also grant +3% to Cold Resistance', value: 3 },
  { id: 'UniqueJewelRadiusLightningResistance', nodeType: 'small', statId: 'explicit.stat_3994876825', rollLine: 'Small Passive Skills in Radius also grant +(2-4)% to Lightning Resistance', probeLine: 'Small Passive Skills in Radius also grant +3% to Lightning Resistance', value: 3 },
  { id: 'UniqueJewelRadiusChaosResistance', nodeType: 'small', statId: 'explicit.stat_2264240911', rollLine: 'Small Passive Skills in Radius also grant +(2-3)% to Chaos Resistance', probeLine: 'Small Passive Skills in Radius also grant +3% to Chaos Resistance', value: 3 },
  { id: 'UniqueJewelRadiusIgniteDurationOnSelf', nodeType: 'small', statId: 'explicit.stat_3474941090', rollLine: 'Small Passive Skills in Radius also grant (4-6)% reduced Ignite Duration on you', probeLine: 'Small Passive Skills in Radius also grant 5% reduced Ignite Duration on you', value: 5 },
  { id: 'UniqueJewelRadiusFreezeDurationOnSelf', nodeType: 'small', statId: 'explicit.stat_860443350', rollLine: 'Small Passive Skills in Radius also grant (4-6)% reduced Freeze Duration on you', probeLine: 'Small Passive Skills in Radius also grant 5% reduced Freeze Duration on you', value: 5 },
  { id: 'UniqueJewelRadiusShockDurationOnSelf', nodeType: 'small', statId: 'explicit.stat_1627878766', rollLine: 'Small Passive Skills in Radius also grant (4-6)% reduced Shock Duration on you', probeLine: 'Small Passive Skills in Radius also grant 5% reduced Shock Duration on you', value: 5 },
  { id: 'UniqueJewelRadiusLife', nodeType: 'small', statId: 'explicit.stat_1809641701', rollLine: 'Small Passive Skills in Radius also grant 1% increased maximum Life', probeLine: 'Small Passive Skills in Radius also grant 1% increased maximum Life', value: 1, legacy: true },
  { id: 'UniqueJewelRadiusMana', nodeType: 'small', statId: 'explicit.stat_1247628870', rollLine: 'Small Passive Skills in Radius also grant 1% increased maximum Mana', probeLine: 'Small Passive Skills in Radius also grant 1% increased maximum Mana', value: 1, legacy: true },
  { id: 'UniqueJewelRadiusDamageAsFire', nodeType: 'notable', statId: 'explicit.stat_338620903', rollLine: 'Notable Passive Skills in Radius also grant Gain (2-4)% of Damage as Extra Fire Damage', probeLine: 'Notable Passive Skills in Radius also grant Gain 3% of Damage as Extra Fire Damage', value: 3 },
  { id: 'UniqueJewelRadiusDamageAsCold', nodeType: 'notable', statId: 'explicit.stat_833138896', rollLine: 'Notable Passive Skills in Radius also grant Gain (2-4)% of Damage as Extra Cold Damage', probeLine: 'Notable Passive Skills in Radius also grant Gain 3% of Damage as Extra Cold Damage', value: 3 },
  { id: 'UniqueJewelRadiusDamageAsLightning', nodeType: 'notable', statId: 'explicit.stat_852470634', rollLine: 'Notable Passive Skills in Radius also grant Gain (2-4)% of Damage as Extra Lightning Damage', probeLine: 'Notable Passive Skills in Radius also grant Gain 3% of Damage as Extra Lightning Damage', value: 3 },
  { id: 'UniqueJewelRadiusDamageAsChaos', nodeType: 'notable', statId: 'explicit.stat_2603051299', rollLine: 'Notable Passive Skills in Radius also grant Gain (2-4)% of Damage as Extra Chaos Damage', probeLine: 'Notable Passive Skills in Radius also grant Gain 3% of Damage as Extra Chaos Damage', value: 3 },
  { id: 'UniqueJewelRadiusSpirit', nodeType: 'notable', statId: 'explicit.stat_3991877392', rollLine: 'Notable Passive Skills in Radius also grant +(6-8) to Spirit', probeLine: 'Notable Passive Skills in Radius also grant +7 to Spirit', value: 7 },
  { id: 'UniqueJewelRadiusPercentStrenth', nodeType: 'notable', statId: 'explicit.stat_1842384813', rollLine: 'Notable Passive Skills in Radius also grant (2-3)% increased Strength', probeLine: 'Notable Passive Skills in Radius also grant 3% increased Strength', value: 3 },
  { id: 'UniqueJewelRadiusPercentDexterity', nodeType: 'notable', statId: 'explicit.stat_2717786748', rollLine: 'Notable Passive Skills in Radius also grant (2-3)% increased Dexterity', probeLine: 'Notable Passive Skills in Radius also grant 3% increased Dexterity', value: 3 },
  { id: 'UniqueJewelRadiusPercentIntelligence', nodeType: 'notable', statId: 'explicit.stat_40618390', rollLine: 'Notable Passive Skills in Radius also grant (2-3)% increased Intelligence', probeLine: 'Notable Passive Skills in Radius also grant 3% increased Intelligence', value: 3 },
  { id: 'UniqueJewelRadiusMaxFireResistance', nodeType: 'notable', statId: 'explicit.stat_4151994709', rollLine: 'Notable Passive Skills in Radius also grant +1% to Maximum Fire Resistance', probeLine: 'Notable Passive Skills in Radius also grant +1% to Maximum Fire Resistance', value: 1 },
  { id: 'UniqueJewelRadiusMaxColdResistance', nodeType: 'notable', statId: 'explicit.stat_1862508014', rollLine: 'Notable Passive Skills in Radius also grant +1% to Maximum Cold Resistance', probeLine: 'Notable Passive Skills in Radius also grant +1% to Maximum Cold Resistance', value: 1 },
  { id: 'UniqueJewelRadiusMaxLightningResistance', nodeType: 'notable', statId: 'explicit.stat_2217513089', rollLine: 'Notable Passive Skills in Radius also grant +1% to Maximum Lightning Resistance', probeLine: 'Notable Passive Skills in Radius also grant +1% to Maximum Lightning Resistance', value: 1 },
  { id: 'UniqueJewelRadiusMaxChaosResistance', nodeType: 'notable', statId: 'explicit.stat_1731760476', rollLine: 'Notable Passive Skills in Radius also grant +1% to Maximum Chaos Resistance', probeLine: 'Notable Passive Skills in Radius also grant +1% to Maximum Chaos Resistance', value: 1 },
];

export interface ResolvedUniqueTarget {
  uniqueName?: string;
  itemType: string;
  uniqueOnly?: boolean;
  category: string;
}

/**
 * Resolves realm-accurate trade2 `name` / `type` filters for a unique jewel.
 * On CN (`poe.game.qq.com`), `query.name` is emitted only when backed by an
 * official `origin === null` translation; otherwise falls back cleanly to
 * `rarity: 'unique'` + official localized `type` + unique-exclusive stat IDs.
 */
export function resolveUniqueJewelTarget(
  mode: UniqueJewelMode,
  realm: TradeRealm,
  cnOfficialName?: string | null,
  cnBaseName?: string | null,
): ResolvedUniqueTarget {
  const meta = UNIQUE_JEWEL_META[mode];
  if (realm === 'intl') {
    return {
      uniqueName: meta.englishName,
      itemType: meta.englishBase,
      category: 'jewel',
    };
  }
  const itemType = cnBaseName && cnBaseName !== meta.englishBase ? cnBaseName : meta.englishBase;
  if (cnOfficialName && cnOfficialName !== meta.englishName) {
    return {
      uniqueName: cnOfficialName,
      itemType,
      category: 'jewel',
    };
  }
  return {
    itemType,
    uniqueOnly: true,
    category: 'jewel',
  };
}
