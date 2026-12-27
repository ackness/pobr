import { parseRawItemText } from "./pobXmlMeta";

// Fixed equipment from the 1.0.1.2.2 facts-generated projection only
// (rules/policies/uniques, no legacy entries or variable mod pools).
const templates = [
  `Molten Tenet
Plate Belt
Implicits: 2
+(140-180) to Armour
Has (1-3) Charm Slot
Gain 10% of Physical Damage as Extra Fire Damage
+(10-20) to Strength
+(30-50)% to Fire Resistance
+(25-50)% of Armour also applies to Fire Damage
Enemies in your Presence Gain 10% of their Physical Damage as Extra Fire Damage
10% of Fire Damage prevented Recouped as Life`,
  `Duskblight
Bold Sabatons
Implicits: 1
Grants Skill: Level (1-20) Impurity
(20-25)% increased Movement Speed
(120-150)% increased Armour and Evasion
(20-30)% increased Light Radius
+(40-50)% of Armour also applies to Chaos Damage
(40-50)% of Evasion Rating also grants Chaos Damage reduction`,
  `Kaom's Roots
Monument Greaves
Implicits: 1
Grants Skill: Level (1-20) Mountain's Wake
+(200-350) to maximum Life
Cannot be Knocked Back
Cannot be Light Stunned
Your speed is unaffected by Slows
Consume 1 Crushing Pressure to Trigger Mountain's Wake every 0.20 seconds while moving
Gain 1 Crushing Pressure every 0.25 seconds while stationary, up to a maximum of 15`,
  `The Flame of Hope
Tribal Bow
Implicits: 2
Targets can be affected by +1 of your Poisons at the same time
Grants Skill: Level (1-20) Blazing Vortex
Adds (152-195) to (449-517) Fire Damage
(10-20)% increased Attack Speed
Ignites inflicted with this Weapon Spread to other Enemies that stay within 2 metres for 0.5 seconds
Modifiers which make Ignite deal damage faster also affect how quickly it Spreads
Ignites you inflict deal Damage (50-100)% faster
Avatar of Fire`,
  `Winter's Bite
Glass Shank
Implicits: 0
No Physical Damage
Adds (8-10) to (15-18) Cold Damage
Hits with this Weapon Impale Frozen Enemies 5 times
Treat Cold Damage as though it was Physical for determining Impale Magnitude
Freezes targets with Opening Blows, no more than once per enemy
(40-50)% less Freeze Duration on Enemies`,
  `The Hallowed Monarch
Lavish Crown
Implicits: 1
Grants Skill: Level (1-20) Holyflame Link
(150-200)% increased Armour and Energy Shield
+(10-15) to all Attributes
+(10-15)% to all Elemental Resistances
50% increased Light Radius
On Killing a Rare monster, a random Linked Minion gains its Modifiers for 60 seconds`,
  `Aegis Aurora
Deified Crest Shield
Implicits: 1
Grants Skill: Raise Shield
(200-300)% increased Armour and Energy Shield
+5% to Maximum Cold Resistance
+(15-25)% to all Elemental Resistances
Recover Energy Shield equal to 2% of Armour over 4 seconds when you Block`,
  `Riptide
Seaglass Spear
Implicits: 3
Grants Skill: Spear Throw
Strikes are Ancestrally Boosted, no more than once every 6 seconds
Grants Skill: Level (1-20) Tasalio's Charge
Adds (118-138) to (212-242) Cold Damage
Gain (15-25)% of Damage as Extra Cold Damage against Frozen targets
+(5-7)% to Critical Hit Chance
+(20-30) to Dexterity
(200-300)% increased Freeze Buildup inflicted on Parried targets`,
];

export function uniqueDrafts(percent: number) {
  return templates.map((raw, i) => {
    const rolled = raw.replace(/\((\d+)-(\d+)\)/g, (_, min, max) =>
      String(Math.round(Number(min) + ((Number(max) - Number(min)) * percent) / 100)),
    );
    return parseRawItemText(`unique:${i}:${percent}`, `Rarity: UNIQUE\n${rolled}`);
  });
}
