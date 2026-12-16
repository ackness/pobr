//! Rage: a resource whose every point makes attacks hit harder.
//!
//! The rules, as the game's own stats and constants define them:
//!
//! - A character has Rage only if something lets it gain Rage. How much it
//!   holds is the player's statement about combat (the `multiplierRage` config
//!   input), clamped between Minimum and Maximum Rage.
//! - Maximum Rage is the game constant `BaseMaximumRage` plus the
//!   `maximum_rage` stat, with its increases.
//! - Each point grants 1% more Attack damage (the character's inherent
//!   `attack_damage_final_permyriad_per_rage = 100`). Modifiers to the
//!   "inherent effects from having Rage" (`rage_effect_+%`) scale how many
//!   points count; the count is a whole number
//!   (`effective_rage_for_per_rage_effects`). "Rage grants Spell damage
//!   instead of Attack damage" moves the effect to spells.
//! - "Each Rage also grants …" and "per Rage" modifiers read the same counts.
//!
//! The stage writes what the rest of the calculation reads: the more-damage
//! modifier, the `Rage` and `RageEffect` multipliers, the `Rage` stat and the
//! `HaveMaximumRage` condition.

use pobr_data::constants::ATTACK_DAMAGE_MORE_PER_RAGE;
use pobr_data::prelude::*;

use crate::{CalcConfig, ModDb, Modifier};

use super::Env;

/// Source of the injected modifier; also the guard against applying it twice.
const RAGE_SOURCE: &str = "Rage";

/// Applies the character's Rage. Does nothing out of combat or for a
/// character that cannot gain Rage.
pub fn apply_rage(env: &mut Env) {
    if !env.player.mod_db.flag(&env.cfg, "Condition:CanGainRage")
        && let Some(slot) = super::utility::rage_charm_source(env)
    {
        let origin = ModifierSource::new(super::constants::flask_charm_source(slot));
        env.player
            .mod_db
            .add_mod(Modifier::flag("Condition:CanGainRage").with_origin(origin));
    }
    apply_actor_rage(&mut env.player.mod_db, &mut env.cfg);
}

/// Applies the Rage of one actor (the character or a minion), from its own
/// modifiers and calculation context. Every actor that can gain Rage holds
/// its own: a minion's comes from its own stated Rage, never the character's.
pub(crate) fn apply_actor_rage(db: &mut ModDb, cfg: &mut CalcConfig) {
    let Some(state) = rage_state(db, cfg) else {
        return;
    };
    let applied = db
        .named("Damage")
        .any(|modifier| modifier.source.as_deref() == Some(RAGE_SOURCE));
    if !applied && state.effective != 0.0 {
        let origin = ModifierSource::new(SourceId::new(SourceKind::Buff, "buff.Rage"))
            .with_raw_text(format!("{} Rage", state.rage));
        db.add_mod(
            Modifier::number(
                "Damage",
                ModType::More,
                state.effective * ATTACK_DAMAGE_MORE_PER_RAGE,
            )
            .with_flags(state.flags)
            .with_source(RAGE_SOURCE)
            .with_origin(origin),
        );
    }
    state.write(cfg);
}

/// What an actor's Rage comes to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RageState {
    rage: f64,
    effective: f64,
    maximum: f64,
    flags: ModFlags,
}

impl RageState {
    /// Writes the multipliers, stat and condition the rest of the
    /// calculation reads.
    pub(crate) fn write(&self, cfg: &mut CalcConfig) {
        cfg.multipliers.insert("Rage".into(), self.rage);
        cfg.multipliers.insert("RageEffect".into(), self.effective);
        cfg.stats.insert("Rage".into(), self.rage);
        if self.rage > 0.0 && self.rage >= self.maximum {
            cfg.conditions.insert("HaveMaximumRage".into(), true);
        }
    }
}

/// Current and maximum Rage for a source that can grant it. A charm's
/// per-use view queries these without applying a Rage buff to the actor.
pub(super) fn rage_amounts(db: &ModDb, cfg: &CalcConfig) -> (f64, f64) {
    let scaled = |name: &str, base: f64| {
        let names = [name];
        (base + db.sum_by_name(ModType::Base, cfg, &names))
            * (1.0 + db.sum_by_name(ModType::Inc, cfg, &names) / 100.0)
            * db.more_by_name(cfg, &names)
    };
    let maximum = scaled("MaximumRage", cfg.constants.game().base_maximum_rage).max(0.0);
    let minimum = db
        .sum_by_name(ModType::Base, cfg, &["MinimumRage"])
        .clamp(0.0, maximum);
    // The stated Rage is a combat input for a character that can gain Rage:
    // read it in that context without switching either condition on for the
    // rest of the calculation.
    let mut stated_cfg = cfg.clone();
    stated_cfg.conditions.insert("Combat".into(), true);
    stated_cfg.conditions.insert("CanGainRage".into(), true);
    let stated = db.sum_by_name(ModType::Base, &stated_cfg, &["Multiplier:RageStack"])
        + cfg.multiplier("RageStack");
    // gain_max_rage_on_rage_gain_from_hit_%_chance. The caller states a
    // successful roll immediately before the snapshot.
    let filled = cfg.condition("RageOnHitFilledRage")
        && db.sum_by_name(ModType::Base, cfg, &["MaxRageOnHitChance"]) > 0.0;
    let rage = if filled {
        maximum
    } else {
        stated.clamp(minimum, maximum)
    };
    (rage, maximum)
}

/// An actor's Rage, or `None` out of combat or when it cannot gain Rage.
pub(crate) fn rage_state(db: &ModDb, cfg: &CalcConfig) -> Option<RageState> {
    if !cfg.mode_combat {
        return None;
    }
    let rage_name = ["RageRegen"];
    let can_gain = db.flag(cfg, "Condition:CanGainRage")
        || cfg.condition("CanGainRage")
        || db.sum_by_name(ModType::Base, cfg, &rage_name) > 0.0
        || db.sum_by_name(ModType::Base, cfg, &["RageOnLifeFlaskExpiry"]) > 0.0
        || (cfg.condition("RageOnHitFilledRage")
            && db.sum_by_name(ModType::Base, cfg, &["MaxRageOnHitChance"]) > 0.0);
    if !can_gain {
        return None;
    }

    let (rage, maximum) = rage_amounts(db, cfg);
    let effect_names = ["RageEffect"];
    let effective = db.override_(cfg, "RageEffect").unwrap_or_else(|| {
        (rage
            * (1.0 + db.sum_by_name(ModType::Inc, cfg, &effect_names) / 100.0)
            * db.more_by_name(cfg, &effect_names))
        .floor()
    });
    let flags = if db.flag(cfg, "Condition:RageSpellDamage") {
        ModFlags::SPELL
    } else {
        ModFlags::ATTACK
    };
    Some(RageState {
        rage,
        effective,
        maximum,
        flags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModTag;
    use crate::calc::{Actor, ActorBaseStats};

    /// A character in combat that states `stated` Rage, with `extra` modifiers.
    fn run(stated: f64, extra: Vec<Modifier>) -> Env {
        let mut player = Actor::new(1, ActorBaseStats::default());
        // The config input's own shape: it counts in combat, for a character
        // that can gain Rage.
        player.mod_db.add_mod(
            Modifier::number("Multiplier:RageStack", ModType::Base, stated)
                .with_tag(ModTag::condition("Combat", false))
                .with_tag(ModTag::condition("CanGainRage", false)),
        );
        player.mod_db.add_list(extra);
        let mut env = Env::new(player);
        env.cfg = env.cfg.with_mode_combat(true);
        apply_rage(&mut env);
        env
    }

    fn can_gain() -> Modifier {
        Modifier::flag("Condition:CanGainRage")
    }

    /// The more-damage percentage `flags` sees.
    fn more_damage(env: &Env, flags: ModFlags) -> f64 {
        let cfg = env.cfg.clone().with_flags(flags);
        (env.player.mod_db.more_by_name(&cfg, &["Damage"]) - 1.0) * 100.0
    }

    #[test]
    fn each_rage_is_one_percent_more_attack_damage() {
        let env = run(30.0, vec![can_gain()]);
        assert_eq!(more_damage(&env, ModFlags::ATTACK).round(), 30.0);
        assert_eq!(more_damage(&env, ModFlags::SPELL).round(), 0.0);
        assert_eq!(env.cfg.multiplier("Rage"), 30.0);
        assert_eq!(env.cfg.multiplier("RageEffect"), 30.0);
        assert_eq!(env.cfg.stat("Rage"), 30.0);
        assert!(env.cfg.condition("HaveMaximumRage"));
    }

    #[test]
    fn a_character_that_cannot_gain_rage_has_none() {
        let env = run(30.0, vec![]);
        assert_eq!(more_damage(&env, ModFlags::ATTACK).round(), 0.0);
        assert_eq!(env.cfg.multiplier("Rage"), 0.0);
        assert!(!env.cfg.condition("HaveMaximumRage"));
    }

    #[test]
    fn rage_regeneration_is_a_way_to_gain_rage() {
        let regen = Modifier::number("RageRegen", ModType::Base, 4.5);
        assert_eq!(
            more_damage(&run(20.0, vec![regen]), ModFlags::ATTACK).round(),
            20.0
        );
    }

    #[test]
    fn stated_rage_is_held_between_minimum_and_maximum() {
        let over = run(50.0, vec![can_gain()]);
        assert_eq!(
            over.cfg.multiplier("Rage"),
            over.cfg.constants.game().base_maximum_rage
        );

        let raised = run(
            50.0,
            vec![
                can_gain(),
                Modifier::number("MaximumRage", ModType::Base, 4.0),
            ],
        );
        assert_eq!(raised.cfg.multiplier("Rage"), 34.0);

        let floor = run(
            0.0,
            vec![
                can_gain(),
                Modifier::number("MinimumRage", ModType::Base, 10.0),
            ],
        );
        assert_eq!(floor.cfg.multiplier("Rage"), 10.0);
        assert!(!floor.cfg.condition("HaveMaximumRage"));
    }

    /// Berserk at 63% increased Rage effect: 30 Rage counts as 48, not 48.9.
    #[test]
    fn rage_effect_scales_the_count_to_a_whole_number() {
        let env = run(
            30.0,
            vec![
                can_gain(),
                Modifier::number("RageEffect", ModType::Inc, 63.0),
            ],
        );
        assert_eq!(env.cfg.multiplier("Rage"), 30.0);
        assert_eq!(env.cfg.multiplier("RageEffect"), 48.0);
        assert_eq!(more_damage(&env, ModFlags::ATTACK).round(), 48.0);
    }

    #[test]
    fn rage_can_grant_spell_damage_instead() {
        let env = run(
            30.0,
            vec![can_gain(), Modifier::flag("Condition:RageSpellDamage")],
        );
        assert_eq!(more_damage(&env, ModFlags::SPELL).round(), 30.0);
        assert_eq!(more_damage(&env, ModFlags::ATTACK).round(), 0.0);
    }

    #[test]
    fn applying_twice_adds_nothing() {
        let mut env = run(30.0, vec![can_gain()]);
        apply_rage(&mut env);
        assert_eq!(more_damage(&env, ModFlags::ATTACK).round(), 30.0);
    }

    #[test]
    fn out_of_combat_there_is_no_rage() {
        let mut player = Actor::new(1, ActorBaseStats::default());
        player.mod_db.add_mod(can_gain());
        player.mod_db.add_mod(
            Modifier::number("Multiplier:RageStack", ModType::Base, 30.0)
                .with_tag(ModTag::condition("Combat", false))
                .with_tag(ModTag::condition("CanGainRage", false)),
        );
        let mut env = Env::new(player);
        apply_rage(&mut env);
        assert_eq!(more_damage(&env, ModFlags::ATTACK).round(), 0.0);
    }
}
