//! Withered: increased Chaos damage taken in early access; increased damage over time taken in 1.0.
//!
//! The rules, as the game defines the debuff:
//!
//! - Each stack makes the target take 5% increased damage in that category, and a target
//!   holds at most 10 stacks ([`WITHERED_CHAOS_DAMAGE_TAKEN_PER_STACK`],
//!   [`WITHERED_MAXIMUM_STACKS`]).
//! - "Withered Magnitude" (`withered_magnitude_+%`) scales what a stack does.
//!   A stack's value is a whole number, like every stat value.
//! - The `multiplierWitheredStackCount` input takes precedence, including zero.
//!   Otherwise a player who can inflict persistent stacks is assumed to have had
//!   time to reach the cap. A stack count applies only for a
//!   character that can inflict Withered: with one of its own skills, with
//!   its Presence, or with a minion it has. "Minions have 10% chance to
//!   inflict Withered on Hit" does nothing for a character without minions.
//!
//! Only one base damage-taken channel applies. Blackflame extends player-inflicted
//! Withered to Fire Hits in 1.0, and Withering Disintegration extends it to Chaos
//! Hits, without applying a second bonus to Fire or Chaos DoT.

use pobr_data::constants::{WITHERED_CHAOS_DAMAGE_TAKEN_PER_STACK, WITHERED_MAXIMUM_STACKS};
use pobr_data::prelude::*;

use crate::Modifier;

use super::Env;

/// The flag of an actor that can inflict Withered.
pub const CAN_WITHER: &str = "Condition:CanWither";
/// An enabled summoning skill has a support that lets its minion inflict Withered.
pub const MINION_SKILLS_CAN_WITHER: &str = "MinionSkillsCanWither";
/// The Blackflame affix (`wither_inflicted_also_does_fire`).
pub const WITHERED_FIRE_HITS: &str = "WitheredFireHits";
/// The Withering Disintegration keystone affix (1.0: Chaos Hit damage taken).
pub const WITHERED_CHAOS_HITS: &str = "WitheredChaosHits";

/// Source of the injected modifier; also the guard against applying it twice.
const WITHERED_SOURCE: &str = "Withered";

pub(super) fn snapshot(env: &Env) -> (f64, bool) {
    let cfg = &env.cfg;
    if !cfg.mode_effective {
        return (0.0, false);
    }
    let player = &env.player.mod_db;
    let player_can_wither = player.flag(cfg, CAN_WITHER);
    let can_wither = player_can_wither
        || player.flag(cfg, MINION_SKILLS_CAN_WITHER)
        || env
            .minions
            .iter()
            .any(|minion| minion.mod_db.flag(cfg, CAN_WITHER));
    if !can_wither {
        return (0.0, false);
    }

    // Cospri's Will (wither_never_expires) and Blackflame
    // (enemies_you_ignite_wither_does_not_expire). The latter is tied to
    // the player's own Ignite and cannot be inferred from EnemyIgnited.
    let ignited_by_you =
        player.flag(cfg, "Condition:EnemyIgnitedByYou") || cfg.condition("EnemyIgnitedByYou");
    let persists = player_can_wither
        && (player.flag(cfg, "WitheredInfiniteDuration")
            || (ignited_by_you && player.flag(cfg, "WitheredPreservedByIgnite")));
    let enemy = &env.enemy.mod_db;
    let stacks = enemy
        .override_(cfg, "Multiplier:WitheredStack")
        .unwrap_or_else(|| {
            let has_base = enemy
                .named("Multiplier:WitheredStack")
                .any(|m| m.mod_type == ModType::Base && m.matches(cfg));
            if has_base {
                enemy.sum_by_name(ModType::Base, cfg, &["Multiplier:WitheredStack"])
            } else if persists {
                WITHERED_MAXIMUM_STACKS
            } else {
                0.0
            }
        });
    (stacks.clamp(0.0, WITHERED_MAXIMUM_STACKS), persists)
}

/// Applies the Withered the enemy is stated to hold. Does nothing outside the
/// effective view, or when nothing of the character's can inflict Withered.
pub fn apply_withered(env: &mut Env) {
    let cfg = &env.cfg;
    let player = &env.player.mod_db;
    let (stacks, _) = snapshot(env);
    let taken = if cfg.constants.poe_1_0_enemy_rules {
        "DamageTakenOverTime"
    } else {
        "ChaosDamageTaken"
    };
    if stacks == 0.0
        || env
            .enemy
            .mod_db
            .named(taken)
            .any(|modifier| modifier.source.as_deref() == Some(WITHERED_SOURCE))
    {
        return;
    }

    let magnitude = ["WitherEffect"];
    let per_stack = (WITHERED_CHAOS_DAMAGE_TAKEN_PER_STACK
        * (1.0 + player.sum_by_name(ModType::Inc, cfg, &magnitude) / 100.0)
        * player.more_by_name(cfg, &magnitude))
    .floor();
    let effect = stacks * per_stack;
    if effect == 0.0 {
        return;
    }
    let origin = ModifierSource::new(SourceId::new(SourceKind::Buff, "debuff.Withered"))
        .with_raw_text(format!("{stacks} Withered"));
    env.enemy.mod_db.add_mod(
        Modifier::number(taken, ModType::Inc, effect)
            .with_source(WITHERED_SOURCE)
            .with_origin(origin.clone()),
    );
    let reduced_per_stack = player.sum_by_name(ModType::Base, cfg, &["WitheredReducedEnemyDamage"]);
    if reduced_per_stack > 0.0 {
        let reduced = (reduced_per_stack
            * (1.0 + player.sum_by_name(ModType::Inc, cfg, &magnitude) / 100.0)
            * player.more_by_name(cfg, &magnitude))
        .floor()
            * stacks;
        if reduced > 0.0 {
            env.enemy.mod_db.add_mod(
                Modifier::number("Damage", ModType::Inc, -reduced)
                    .with_source(WITHERED_SOURCE)
                    .with_origin(origin.clone()),
            );
        }
    }
    if cfg.constants.poe_1_0_enemy_rules && player.flag(cfg, CAN_WITHER) {
        for (flag_name, damage_taken) in [
            (WITHERED_FIRE_HITS, "FireDamageTaken"),
            (WITHERED_CHAOS_HITS, "ChaosDamageTaken"),
        ] {
            if !player.flag(cfg, flag_name) {
                continue;
            }
            let origin = player
                .flag_source(cfg, flag_name)
                .cloned()
                .unwrap_or_else(|| origin.clone())
                .with_stat(damage_taken)
                .with_mod_type(ModType::Inc);
            env.enemy.mod_db.add_mod(
                Modifier::number(damage_taken, ModType::Inc, effect)
                    .with_keyword_flags(KeywordFlags::HIT)
                    .with_source(WITHERED_SOURCE)
                    .with_origin(origin),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModTag;
    use crate::calc::{Actor, ActorBaseStats};

    /// An enemy stated to hold `stated` Withered, facing a character with
    /// `player` modifiers, in the effective view unless `effective` is false.
    fn run(stated: f64, player: Vec<Modifier>, effective: bool) -> Env {
        let mut actor = Actor::new(1, ActorBaseStats::default());
        actor.mod_db.add_list(player);
        let mut env = Env::new(actor);
        // The config input's own shape: it counts in the effective view.
        env.enemy.mod_db.add_mod(
            Modifier::number("Multiplier:WitheredStack", ModType::Base, stated)
                .with_tag(ModTag::condition("Effective", false)),
        );
        env.cfg = env.cfg.with_mode_effective(effective);
        apply_withered(&mut env);
        env
    }

    fn can_wither() -> Modifier {
        Modifier::flag(CAN_WITHER)
    }

    /// The enemy's increased Chaos Damage taken, in percent.
    fn chaos_taken(env: &Env) -> f64 {
        let cfg = env.cfg.clone().with_damage_type(DamageType::Chaos);
        env.enemy
            .mod_db
            .sum_by_name(ModType::Inc, &cfg, &["ChaosDamageTaken"])
    }

    #[test]
    fn each_stack_is_five_percent_increased_chaos_damage_taken() {
        assert_eq!(chaos_taken(&run(1.0, vec![can_wither()], true)), 5.0);
        assert_eq!(chaos_taken(&run(7.0, vec![can_wither()], true)), 35.0);
    }

    #[test]
    fn new_withered_scales_fire_and_chaos_dots_once_even_with_blackflame() {
        use crate::calc::{
            ailment::{ailment_scoped_cfg, effmult_for_ailment},
            offence::enemy_damage_multiplier,
            skill_dot::calc_skill_dot,
        };
        let mut env = run(
            0.0,
            vec![can_wither(), Modifier::flag(WITHERED_FIRE_HITS)],
            true,
        );
        std::sync::Arc::make_mut(&mut env.cfg.constants).poe_1_0_enemy_rules = true;
        env.enemy.mod_db.add_mod(Modifier::number(
            "Multiplier:WitheredStack",
            ModType::Base,
            12.0,
        ));
        apply_withered(&mut env);
        apply_withered(&mut env);
        let hit_cfg = env.cfg.clone().with_keyword_flags(KeywordFlags::HIT);
        for (ty, expected) in [(DamageType::Fire, 1.5), (DamageType::Chaos, 1.0)] {
            assert_eq!(
                enemy_damage_multiplier(&env.player.mod_db, &env.enemy.mod_db, &hit_cfg, ty, 100.0),
                expected
            );
        }
        for (ty, stat, ailment) in [
            (DamageType::Fire, "FireDot", AilmentType::Ignite),
            (DamageType::Chaos, "ChaosDot", AilmentType::Poison),
        ] {
            let ailment_cfg = ailment_scoped_cfg(&hit_cfg, ailment);
            assert_eq!(
                effmult_for_ailment(&env.enemy.mod_db, &ailment_cfg, ty, true),
                1.5
            );
            let mut source = crate::ModDb::new();
            source.add_mod(Modifier::number(stat, ModType::Base, 100.0));
            assert_eq!(
                calc_skill_dot(&source, &env.enemy.mod_db, &hit_cfg, &Default::default())
                    .skill_total_dot,
                150.0
            );
        }

        let mut chaos_env = run(
            0.0,
            vec![can_wither(), Modifier::flag(WITHERED_CHAOS_HITS)],
            true,
        );
        std::sync::Arc::make_mut(&mut chaos_env.cfg.constants).poe_1_0_enemy_rules = true;
        chaos_env.enemy.mod_db.add_mod(Modifier::number(
            "Multiplier:WitheredStack",
            ModType::Base,
            10.0,
        ));
        apply_withered(&mut chaos_env);
        apply_withered(&mut chaos_env);
        for (ty, expected) in [(DamageType::Chaos, 1.5), (DamageType::Fire, 1.0)] {
            assert_eq!(
                enemy_damage_multiplier(
                    &chaos_env.player.mod_db,
                    &chaos_env.enemy.mod_db,
                    &hit_cfg,
                    ty,
                    100.0,
                ),
                expected
            );
        }
        let poison_cfg = ailment_scoped_cfg(&hit_cfg, AilmentType::Poison);
        assert_eq!(
            effmult_for_ailment(
                &chaos_env.enemy.mod_db,
                &poison_cfg,
                DamageType::Chaos,
                true
            ),
            1.5
        );
        let mut source = crate::ModDb::new();
        source.add_mod(Modifier::number("ChaosDot", ModType::Base, 100.0));
        assert_eq!(
            calc_skill_dot(
                &source,
                &chaos_env.enemy.mod_db,
                &hit_cfg,
                &Default::default(),
            )
            .skill_total_dot,
            150.0
        );
    }

    #[test]
    fn a_target_holds_at_most_ten_stacks() {
        assert_eq!(chaos_taken(&run(10.0, vec![can_wither()], true)), 50.0);
        assert_eq!(chaos_taken(&run(15.0, vec![can_wither()], true)), 50.0);
    }

    #[test]
    fn a_character_that_cannot_inflict_withered_gains_nothing_from_stated_stacks() {
        assert_eq!(chaos_taken(&run(10.0, vec![], true)), 0.0);
    }

    #[test]
    fn stacks_are_a_statement_about_the_effective_view() {
        assert_eq!(chaos_taken(&run(10.0, vec![can_wither()], false)), 0.0);
    }

    /// 5 x 1.2 = 6 per stack; 5 x 1.1 = 5.5 is still 5, a whole number.
    #[test]
    fn magnitude_scales_a_stack_to_a_whole_number() {
        let magnitude = |inc: f64| Modifier::number("WitherEffect", ModType::Inc, inc);
        let with = |inc: f64| chaos_taken(&run(10.0, vec![can_wither(), magnitude(inc)], true));
        assert_eq!(with(20.0), 60.0);
        assert_eq!(with(10.0), 50.0);
        assert_eq!(with(40.0), 70.0);
    }

    #[test]
    fn a_minion_that_can_inflict_withered_is_enough() {
        let mut actor = Actor::new(1, ActorBaseStats::default());
        actor.mod_db.add_list(Vec::<Modifier>::new());
        let mut env = Env::new(actor);
        env.enemy.mod_db.add_mod(
            Modifier::number("Multiplier:WitheredStack", ModType::Base, 4.0)
                .with_tag(ModTag::condition("Effective", false)),
        );
        let mut minion = Actor::new(1, ActorBaseStats::default());
        minion.mod_db.add_mod(can_wither());
        env.minions.push(minion);
        env.cfg = env.cfg.with_mode_effective(true);
        apply_withered(&mut env);
        assert_eq!(chaos_taken(&env), 20.0);
    }

    #[test]
    fn applying_twice_changes_nothing() {
        let mut env = run(10.0, vec![can_wither()], true);
        apply_withered(&mut env);
        assert_eq!(chaos_taken(&env), 50.0);
    }
}
