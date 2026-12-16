//! Typed registries for calculation-pass conditions and multipliers.
//!
//! Each entry is the single source of truth shared between the calculation pass
//! that writes it and [`super::session::CalculationSession`]'s diagnostics
//! (`unset_conditions`, `unprovided_multipliers`).

#[macro_export]
macro_rules! define_pass_registry {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $(
                $(#[$vmeta:meta])*
                $variant:ident => $wire:expr
            ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $(
                $(#[$vmeta])*
                $variant,
            )+
        }

        impl $name {
            /// Every registered entry, in declaration order.
            pub const ALL: &'static [Self] = &[
                $(Self::$variant,)+
            ];

            /// Wire name written to [`crate::CalcConfig`] and matched in
            /// modifier condition/multiplier tags.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)+
                }
            }

            /// Resolves a variable name to its registered entry, if any.
            ///
            /// A linear scan over [`Self::ALL`], not a `match` on `$wire`: once a
            /// macro captures a wire name as an `expr` fragment, rustc no longer
            /// accepts it in pattern position, even for a `pub const` path.
            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|variant| variant.as_str() == name)
            }

            /// Whether `name` is registered in this table.
            pub fn contains(name: &str) -> bool {
                Self::from_name(name).is_some()
            }
        }
    };
}

define_pass_registry! {
    /// Conditions a pass of the calculation works out for itself, for the hit
    /// or hand it is computing or from what the character has in effect. Absent
    /// from the condition map, they do not hold; nothing is missing.
    pub enum PassCondition {
        // `calc::skill_mechanics`: explicitly configured progress of a timed curse.
        CurseDurationHalfExpired => "CurseDurationHalfExpired",
        // `calc::offence` and `calc::crit_pass`: the critical and the
        // non-critical half of a hit.
        CriticalStrike => "CriticalStrike",
        // `calc::hand_pass`: the main-hand and the off-hand pass of an attack.
        MainHandAttack => "MainHandAttack",
        OffHandAttack => "OffHandAttack",
        // `calc::hand_pass`: each hand contributes at its own actual cadence.
        ScheduledDualWieldHits => "ScheduledDualWieldHits",
        // Projected by `calc::rage` and the charge counts for their own queries;
        // the orchestration bridges the config entries gated on combat.
        Combat => "Combat",
        CanGainRage => "CanGainRage",
        HaveMaximumRage => "HaveMaximumRage",
        // `calc::ailment_apply`: Chill and Shock on the enemy.
        EnemyChilled => "EnemyChilled",
        EnemyShocked => "EnemyShocked",
        // Redflare Conduit after an explicitly timed maximum-charge transition.
        Shocked => "Shocked",
        // `calc::buff_pass`: curses and marks on the enemy.
        EnemyCursed => "EnemyCursed",
        EnemyMarked => "EnemyMarked",
        // `env_finalize`: states granted by active enemy-side modifiers.
        EnemyIntimidated => "EnemyIntimidated",
        EnemyInPresence => "EnemyInPresence",
        EnemyCrushed => "EnemyCrushed",
        EnemyHindered => "EnemyHindered",
        EnemyDebilitated => "EnemyDebilitated",
        EnemyBleedAggravated => "EnemyBleedAggravated",
        // `calc::combat_effects::apply_abyssal_wasting`: active Abyssal Wasting on enemy.
        EnemyAbyssalWasted => "EnemyAbyssalWasted",
        // `calc::armour_break`: derived from the enemy's remaining Armour.
        EnemyArmourBroken => "EnemyArmourBroken",
        EnemyArmourFullyBroken => "EnemyArmourFullyBroken",
        EnemyMaimed => "EnemyMaimed",
        AlwaysHeavyStunning => "AlwaysHeavyStunning",
        Sprinting => "Sprinting",
        // `rules::buff_expander`: the Elusive handler.
        Elusive => "Elusive",
        // `bridge_player_conditions`: from the flag of what grants it.
        CanUseBondedModifiers => "CanUseBondedModifiers",
        CanBeElusive => "CanBeElusive",
        BallistaSkill => "BallistaSkill",
        SandDiskStatSet => "SandDiskStatSet",
        SelfUsedSlam => "SelfUsedSlam",
        SorceryWard => crate::calc::constants::SORCERY_WARD,
        CeremonialAblution => crate::calc::constants::CEREMONIAL_ABLUTION,
        // Set while the character is prepared (`session/preparation.rs`).
        Surrounded => "Surrounded",
        // The weapon set in use, set from the build before the calculation; the
        // other set's modifiers are not meant to apply.
        WeaponSet1 => "WeaponSet1",
        WeaponSet2 => "WeaponSet2",
        WeaponSet3 => "WeaponSet3",
        // `calc::perform`: the selected spell actually pays Life.
        SpellPaysLife => "SpellPaysLife",
        // `calc::perform`: the player's selected skill is empowered.
        Empowered => "Empowered",
        // `session::preparation::bridge_ancestral_boost`: whether the selected attack
        // receives an Ancestral Boost (and its non-legacy snapshot form).
        AncestrallyBoosted => "AncestrallyBoosted",
        AncestralBoostSnapshot => "AncestralBoostSnapshot",
        // `calc::perform`: the selected stat set accepts Shade damage modifiers.
        DamageWithShades => "DamageWithShades",
        // `calc::perform`: a minion using a Command skill.
        CommandableSkill => crate::calc::constants::COMMAND_SKILL,
        // `setup_env::reduce_enemy_exposure`: the character can apply exposure of
        // an element, which the configured exposure waits for.
        CanApplyFireExposure => "CanApplyFireExposure",
        CanApplyColdExposure => "CanApplyColdExposure",
        CanApplyLightningExposure => "CanApplyLightningExposure",
        // Exposed to the Inferno grants ailment_duration_+%_vs_exposed
        // against enemies with an applied Exposure.
        EnemyHasExposure => "EnemyHasExposure",
        // Guiding Palm of the Eye/Heart/Mind (`unqiue_guiding_palm_shrine_*`).
        HasShrineEffect => "HasShrineEffect",
        // Quicksand Hourglass (`AscendancySorceress2Notable8`, Sands of Time).
        HasSandsOfTime => "HasSandsOfTime",
    }
}

impl PassCondition {
    /// Condition for the active source weapon set.
    pub const fn for_weapon_set(set_number: u8) -> Option<Self> {
        match set_number {
            1 => Some(Self::WeaponSet1),
            2 => Some(Self::WeaponSet2),
            3 => Some(Self::WeaponSet3),
            _ => None,
        }
    }
}

define_pass_registry! {
    /// Multipliers worked out by a calculation pass, so neither the config nor a
    /// stored modifier ever holds them.
    pub enum PassMultiplier {
        // `calc::offence`: what the accuracy check gives beyond a certain hit.
        ExcessHitChance => "ExcessHitChance",
        // The lowest of the three attributes, set while the character is prepared.
        LowestAttribute => "LowestAttribute",
        // `calc::perform`: explicitly configured Impales, capped by the character's limit.
        ImpalesOnTarget => "ImpalesOnTarget",
        // `calc::perform`: the configured Earthshatter pillars, capped by the selected gem level.
        EarthshatterPillars => "EarthshatterPillars",
        // The configured parent melee attacks still contributing to Packleader.
        PackleaderMeleeAttacks => "PackleaderMeleeAttacks",
        // `calc::flameblast` / `calc::channel` / `calc::hand_pass`: elapsed channel time
        // (modelled or configured) and Burgeon's support-gem cap.
        ChannelMilliseconds => "ChannelMilliseconds",
        BurgeonDamageCap => "BurgeonDamageCap",
        // `session::preparation`: total increased Culling Strike Threshold (CullPercent INC).
        IncreasedCullingStrikeThreshold => "IncreasedCullingStrikeThreshold",
        // `calc::ailment_apply`: applied enemy Chill/Shock effect projected for
        // player modifiers scaling by enemy ailment magnitude (e.g. Heatshiver).
        ChillEffect => "ChillEffect",
        ShockEffect => "ShockEffect",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn pass_conditions_are_unique_and_round_trip() {
        let mut seen = HashSet::new();
        for &cond in PassCondition::ALL {
            assert!(
                seen.insert(cond.as_str()),
                "duplicate PassCondition name: {}",
                cond.as_str()
            );
            assert_eq!(PassCondition::from_name(cond.as_str()), Some(cond));
            assert!(PassCondition::contains(cond.as_str()));
        }
        assert_eq!(PassCondition::from_name("UnknownCondition"), None);
        assert_eq!(
            PassCondition::for_weapon_set(1),
            Some(PassCondition::WeaponSet1)
        );
        assert_eq!(
            PassCondition::for_weapon_set(2),
            Some(PassCondition::WeaponSet2)
        );
        assert_eq!(
            PassCondition::for_weapon_set(3),
            Some(PassCondition::WeaponSet3)
        );
        assert_eq!(PassCondition::for_weapon_set(4), None);
    }

    #[test]
    fn pass_multipliers_are_unique_and_round_trip() {
        let mut seen = HashSet::new();
        for &mult in PassMultiplier::ALL {
            assert!(
                seen.insert(mult.as_str()),
                "duplicate PassMultiplier name: {}",
                mult.as_str()
            );
            assert_eq!(PassMultiplier::from_name(mult.as_str()), Some(mult));
            assert!(PassMultiplier::contains(mult.as_str()));
        }
        assert_eq!(PassMultiplier::from_name("UnknownMultiplier"), None);
    }
}
