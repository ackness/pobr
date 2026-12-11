//! Rite of Passage's player possession buffs, from the game Mods table:
//! SpiritOfThe{Bear,Boar,Cat,Monkey,Owl,Ox,Snake,Stag,Wolf}PossessedPlayer
//! and SpiritPossessed{Dex,Int,Str}Player (base/mods.json).
//!
//! Possession grants a separate buff: charm effect/quality do not multiply
//! its fixed stats. Shared attribute-family bonuses apply once. The charm's
//! active state and slot limit are resolved before its grant reaches here.
//! Periodic spirit attacks, maim and on-hit armour break are not simulated.
use pobr_data::prelude::*;

use crate::model::modifier::ModExpansion;
use crate::{ModValue, Modifier};

use super::Env;

/// Possession stats: (engine name or game stat to expand, type, value).
pub type SpiritStats = &'static [(&'static str, ModType, f64)];

/// (Spirit name, index in `SPIRIT_FAMILY_STATS`, numeric modifiers, flags).
pub type SpiritDefinition = (&'static str, usize, SpiritStats, &'static [&'static str]);

/// Fixed player buffs, exposed for comparison with the active game's Mods table.
pub const SPIRIT_DEFINITIONS: &[SpiritDefinition] = &[
    (
        "Bear",
        0,
        &[
            ("MaximumLife", ModType::Inc, 20.0),
            ("EnemyHeavyStunBuildup", ModType::Inc, 60.0),
            ("StunThreshold", ModType::Inc, 60.0),
        ],
        &[],
    ),
    (
        "Boar",
        0,
        &[
            ("DamageGainAsFire", ModType::Base, 20.0),
            ("BleedChance", ModType::Base, 100.0),
        ],
        &[],
    ),
    (
        "Ox",
        0,
        &[
            ("SlowEffectOnSelf", ModType::Inc, -50.0),
            ("AilmentThreshold", ModType::Inc, 60.0),
            ("Armour", ModType::Inc, 60.0),
        ],
        &[],
    ),
    (
        "Cat",
        1,
        &[
            ("Evasion", ModType::Inc, 60.0),
            ("CriticalStrikeChance", ModType::Inc, 100.0),
        ],
        &[],
    ),
    (
        "Stag",
        1,
        &[
            ("DamageGainAsLightning", ModType::Base, 20.0),
            ("base_resist_all_elements_%", ModType::Base, 30.0),
        ],
        &[],
    ),
    ("Wolf", 1, &[], &[]),
    (
        "Owl",
        2,
        &[
            ("DamageGainAsCold", ModType::Base, 20.0),
            ("EnergyShield", ModType::Inc, 60.0),
        ],
        &[],
    ),
    (
        "Primate",
        2,
        &[("EnemyFreezeBuildup", ModType::Inc, 60.0)],
        &[
            "PhysicalCanChill",
            "FireCanChill",
            "LightningCanChill",
            "ChaosCanChill",
        ],
    ),
    (
        "Serpent",
        2,
        &[("PoisonChance", ModType::Base, 100.0)],
        &["FireCanPoison", "ColdCanPoison", "LightningCanPoison"],
    ),
];

/// Fixed 1.0.0+ player buffs, matching `SpiritOfThe*PossessedPlayer` in `base/mods.json`.
pub const SPIRIT_DEFINITIONS_1_0: &[SpiritDefinition] = &[
    (
        "Bear",
        0,
        &[
            ("EnemyHeavyStunBuildup", ModType::Inc, 60.0),
            ("StunThreshold", ModType::Inc, 60.0),
            ("LifeRegen", ModType::Inc, 30.0),
            ("DamageTaken", ModType::Inc, -8.0),
        ],
        &[],
    ),
    (
        "Boar",
        0,
        &[
            ("DamageGainAsPhysical", ModType::Base, 20.0),
            ("base_bleeding_effect_+%", ModType::Inc, 50.0),
            ("DamageTaken", ModType::Inc, -8.0),
        ],
        &[],
    ),
    (
        "Ox",
        0,
        &[
            ("SlowEffectOnSelf", ModType::Inc, -50.0),
            ("AilmentThreshold", ModType::Inc, 60.0),
            ("Armour", ModType::Inc, 60.0),
            ("DamageTaken", ModType::Inc, -8.0),
        ],
        &[],
    ),
    (
        "Cat",
        1,
        &[
            ("Evasion", ModType::Inc, 60.0),
            ("CriticalStrikeChance", ModType::Inc, 30.0),
            ("SkillSpeed", ModType::Inc, 10.0),
            ("MovementSpeed", ModType::Inc, 5.0),
        ],
        &[],
    ),
    (
        "Stag",
        1,
        &[
            ("DamageGainAsLightning", ModType::Base, 20.0),
            (
                "additional_maximum_all_elemental_resistances_%",
                ModType::Base,
                3.0,
            ),
            ("MovementSpeed", ModType::Inc, 5.0),
            ("SkillSpeed", ModType::Inc, 10.0),
        ],
        &[],
    ),
    (
        "Wolf",
        1,
        &[
            ("MovementSpeed", ModType::Inc, 5.0),
            ("SkillSpeed", ModType::Inc, 10.0),
        ],
        &[],
    ),
    (
        "Owl",
        2,
        &[
            ("DamageGainAsCold", ModType::Base, 20.0),
            ("EnergyShieldRecharge", ModType::Inc, 25.0),
            ("Damage", ModType::Inc, 30.0),
        ],
        &[],
    ),
    (
        "Primate",
        2,
        &[
            ("ChaosResistance", ModType::Base, 23.0),
            ("ChaosResistMax", ModType::Base, 3.0),
            ("minion_damage_+%", ModType::Inc, 30.0),
        ],
        &[],
    ),
    (
        "Serpent",
        2,
        &[
            ("DamageGainAsChaos", ModType::Base, 20.0),
            ("base_poison_effect_+%", ModType::Inc, 50.0),
            ("Damage", ModType::Inc, 30.0),
        ],
        &[],
    ),
];

/// Shared Strength, Dexterity and Intelligence possession bonuses (pre-1.0).
pub const SPIRIT_FAMILY_STATS: [SpiritStats; 3] = [
    &[("DamageTaken", ModType::Inc, -20.0)],
    &[
        ("SkillSpeed", ModType::Inc, 30.0),
        ("MovementSpeed", ModType::Inc, 15.0),
    ],
    &[("Damage", ModType::Inc, 80.0)],
];

/// Shared family stats were moved onto individual spirits in PoE 2 1.0.
pub const SPIRIT_FAMILY_STATS_1_0: [SpiritStats; 3] = [&[], &[], &[]];

/// Active possession definitions and shared family bonuses for the loaded patch.
pub fn spirit_tables(poe_1_0: bool) -> (&'static [SpiritDefinition], &'static [SpiritStats; 3]) {
    if poe_1_0 {
        (SPIRIT_DEFINITIONS_1_0, &SPIRIT_FAMILY_STATS_1_0)
    } else {
        (SPIRIT_DEFINITIONS, &SPIRIT_FAMILY_STATS)
    }
}

pub(super) fn apply(env: &mut Env) {
    if !env.cfg.mode_combat
        || env
            .player
            .mod_db
            .iter_mods()
            .any(|modifier| modifier.source.as_deref() == Some("CharmSpirit"))
    {
        return;
    }
    let (definitions, family_stats) = spirit_tables(env.cfg.constants.poe_1_0_enemy_rules);
    let mut output = Vec::new();
    let mut families = [false; 3];
    for &(spirit, family, stats, flags) in definitions {
        let name = format!("SpiritPossession:{spirit}");
        let Some(grant) = env
            .player
            .mod_db
            .named(&name)
            .find(|modifier| modifier.matches(&env.cfg))
        else {
            continue;
        };
        let numeric = |name: &str, kind, value| {
            let mut modifier = grant.clone();
            modifier.name = ModName::from(name);
            modifier.mod_type = kind;
            modifier.value = ModValue::Number(value);
            modifier.source = Some("CharmSpirit".into());
            modifier
        };
        let flag = |name: &str| {
            let mut modifier: Modifier = grant.clone();
            modifier.name = ModName::from(name);
            modifier.source = Some("CharmSpirit".into());
            modifier
        };
        for &(stat, kind, value) in stats {
            match stat {
                "base_resist_all_elements_%" => {
                    for name in ["FireResistance", "ColdResistance", "LightningResistance"] {
                        let mut modifier = numeric(name, kind, value);
                        modifier.expanded_from = Some(ModExpansion::AllElementalResistance);
                        output.push(modifier);
                    }
                }
                "additional_maximum_all_elemental_resistances_%" => {
                    for name in ["FireResistMax", "ColdResistMax", "LightningResistMax"] {
                        output.push(numeric(name, kind, value));
                    }
                }
                "base_bleeding_effect_+%" => {
                    let mut modifier = numeric("AilmentMagnitude", kind, value);
                    modifier.keyword_flags = modifier.keyword_flags | KeywordFlags::BLEED;
                    output.push(modifier);
                }
                "base_poison_effect_+%" => {
                    let mut modifier = numeric("AilmentMagnitude", kind, value);
                    modifier.keyword_flags = modifier.keyword_flags | KeywordFlags::POISON;
                    output.push(modifier);
                }
                "minion_damage_+%" => {
                    let inner = numeric("Damage", kind, value);
                    let mut wrapper = grant.clone();
                    wrapper.name = ModName::from("MinionModifier");
                    wrapper.mod_type = ModType::List;
                    wrapper.value = ModValue::NestedMods(vec![inner]);
                    wrapper.source = Some("CharmSpirit".into());
                    output.push(wrapper);
                }
                _ => output.push(numeric(stat, kind, value)),
            }
        }
        output.extend(flags.iter().map(|name| flag(name)));
        if !families[family] {
            families[family] = true;
            let shared = family_stats[family];
            output.extend(
                shared
                    .iter()
                    .map(|(name, kind, value)| numeric(name, *kind, *value)),
            );
        }
    }
    env.player.mod_db.add_list(output);
}
