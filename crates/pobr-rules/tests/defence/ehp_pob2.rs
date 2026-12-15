//! (F-1): integration tests for the new PoB2-parity EHP pipeline.
//!
//! Vendor reference: `vendor/PathOfBuilding-PoE2/src/Modules/CalcDefence.lua`
//! - `numberOfHitsToDie`: :2979-3145 (loop pool drain + recursive acceleration +
//!   overkill fractional fold);
//! - enemy incoming damage placeholder: ConfigOptions.lua:1982-1996;
//! - new max hit: :3540-3697 (TotalHitPool pool-expansion layer + quadratic solve +
//!   smoothing);
//! - not-hit layer: :2015-2026; mitigation layer: :3155-3247; TotalEHP: :3322.
//!
//! After the F-3 parity switchover: canonical `total_ehp`/`*_max_hit` hold the new
//! parity values (`*_pob2` is a same-value alias); the old lowest-max-hit figure is
//! kept in `total_ehp_lowest_max_hit`.

use pobr_calc::calc::actor::{Actor, ActorBaseStats};
use pobr_calc::calc::env::Env;
use pobr_calc::calc::perform::perform;
use pobr_calc::calc::setup_env::setup_enemy;
use pobr_calc::calc::{
    EhpLoopParams, GainWhenHit, MaxHitInputs, MitigationCtx, PoolCtx, PoolState, TypedDamage,
    enemy_damage_placeholder, max_hit_pob2, not_hit_suite, number_of_hits_to_die, reduce_pools,
    taken_hit_per_type,
};
use pobr_calc::{CalcConfig, Modifier};
use pobr_data::prelude::*;

fn player_with(base: ActorBaseStats, mods: Vec<Modifier>) -> Env {
    let mut actor = Actor::new(85, base);
    actor.mod_db.add_list(mods);
    let mut env = Env::new(actor);
    crate::support::add_game_tables(&mut env.cfg);
    env
}

fn default_params() -> EhpLoopParams {
    EhpLoopParams::from_constants(&RuntimeConstants::default(), false)
}

// Game stat reserve_life_instead_of_loss_from_damage_for_x_ms, current
// Widow's Reign: damage reserves Life until 3 seconds without damage to Life.
// No test below advances that timer or automatically disables a skill.
fn widow_mods() -> Vec<Modifier> {
    let mods =
        crate::support::parse_mod("Life that would be lost by taking Damage is instead Reserved")
            .unwrap()
            .mods;
    assert!(
        mods.iter()
            .any(|m| m.name.as_str() == "DamageInsteadReservesLife")
    );
    mods
}

fn widow_pools(life: f64) -> (PoolState, PoolCtx) {
    let db = {
        let mut db = pobr_calc::ModDb::new();
        db.add_list(widow_mods());
        db
    };
    let cfg = CalcConfig::default();
    let base = pobr_calc::calc::PoolBaseStats {
        max_life: life,
        life_recoverable: life,
        ..Default::default()
    };
    let ctx = pobr_calc::calc::build_pool_ctx(
        &db,
        &cfg,
        &pobr_rules::rules::DefenceKeystones::default(),
        &base,
    );
    assert!(ctx.damage_instead_reserves_life);
    (
        pobr_calc::calc::build_pool_state(&db, &cfg, &base, 0.0),
        ctx,
    )
}

#[test]
fn widow_damage_reservation_blocks_recovery_across_serial_hits() {
    let (pools, ctx) = widow_pools(1000.0);
    let hit = TypedDamage {
        physical: 250.0,
        ..Default::default()
    };
    let mut after = reduce_pools(&pools, &hit, &ctx);
    assert_eq!(after.pools.life, 750.0);
    assert_eq!(after.pools.life_reserved_by_damage, 250.0);
    assert_eq!(after.pools.life_recovery_cap(1000.0), 750.0);
    assert!(
        after
            .resources_lost
            .contains(&(DamageType::Physical, "life_reserved", 250.0))
    );
    assert!(
        !after
            .resources_lost
            .iter()
            .any(|(_, layer, _)| *layer == "life")
    );
    after.pools.recover_life(1000.0, 1000.0);
    assert_eq!(after.pools.life, 750.0);
    let next = reduce_pools(&after.pools, &hit, &ctx);
    assert_eq!(next.pools.life, 500.0);
    assert_eq!(next.pools.life_reserved_by_damage, 500.0);
    let quiet_snapshot = reduce_pools(&next.pools, &TypedDamage::default(), &ctx);
    assert_eq!(
        quiet_snapshot.pools, next.pools,
        "no hit does not imply elapsed expiry"
    );

    let params = EhpLoopParams {
        gain: GainWhenHit {
            life: 100.0,
            ..Default::default()
        },
        ..default_params()
    };
    assert_eq!(number_of_hits_to_die(&hit, &pools, &ctx, &params), 4.0);
    assert_eq!(
        number_of_hits_to_die(
            &TypedDamage {
                physical: 1.0,
                ..Default::default()
            },
            &pools,
            &ctx,
            &params,
        ),
        1000.0,
        "accelerated recovery must not expand reservation capacity"
    );
    let normal = PoolCtx {
        damage_instead_reserves_life: false,
        ..ctx
    };
    assert_eq!(number_of_hits_to_die(&hit, &pools, &normal, &params), 6.0);
    let normal_hit = reduce_pools(&pools, &hit, &normal);
    assert_eq!(normal_hit.pools.life_reserved_by_damage, 0.0);
    assert!(
        normal_hit
            .resources_lost
            .contains(&(DamageType::Physical, "life", 250.0))
    );
    assert_eq!(
        number_of_hits_to_die(&hit, &pools, &normal, &default_params()),
        4.0
    );
}

#[test]
fn widow_perform_ehp_does_not_count_block_recovery_as_released_reservation() {
    let run = |equipped: bool, recovery: f64| {
        let mut mods = if equipped { widow_mods() } else { vec![] };
        mods.extend([
            Modifier::number("ShieldBlockChance", ModType::Base, 50.0),
            Modifier::number("LifeOnBlock", ModType::Base, recovery),
        ]);
        let mut env = player_with(
            ActorBaseStats {
                life: 1000.0,
                ..Default::default()
            },
            mods,
        );
        env.enemy.mod_db.add_list([
            Modifier::number("EnemyPhysicalDamage", ModType::Base, 250.0),
            Modifier::flag("NeverCrit"),
        ]);
        perform(&mut env).unwrap();
        env.player.output
    };
    let ordinary = run(false, 100.0);
    let widow = run(true, 100.0);
    let no_recovery = run(true, 0.0);
    assert_eq!(widow.life_recoverable, ordinary.life_recoverable);
    assert_eq!(widow.physical_max_hit, ordinary.physical_max_hit);
    assert!(widow.total_ehp > 0.0);
    assert!(ordinary.total_ehp > widow.total_ehp);
    assert_eq!(widow.total_ehp, no_recovery.total_ehp);
    assert_eq!(
        widow.number_of_mitigated_hits,
        no_recovery.number_of_mitigated_hits
    );
}

#[test]
fn widow_reservation_is_distinct_from_ordinary_missing_life_and_death() {
    let (mut pools, ctx) = widow_pools(1000.0);
    pools.life = 400.0; // Life previously spent on costs, not damage reservation.
    pools.life_reserved_by_damage = 200.0;
    let hit = TypedDamage {
        physical: 300.0,
        ..Default::default()
    };
    let mut after = reduce_pools(&pools, &hit, &ctx);
    assert_eq!(after.pools.life_reserved_by_damage, 500.0);
    assert_eq!(
        after.pools.life, 400.0,
        "reservation only clamps current Life"
    );
    after.pools.recover_life(200.0, 1000.0);
    assert_eq!(
        after.pools.life, 500.0,
        "ordinary missing Life remains recoverable"
    );
    let mut lethal = reduce_pools(
        &after.pools,
        &TypedDamage {
            physical: 600.0,
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(lethal.pools.life, 0.0);
    assert_eq!(lethal.pools.life_reserved_by_damage, 1000.0);
    assert_eq!(lethal.overkill, 100.0);
    lethal.pools.recover_life(1000.0, 1000.0);
    assert_eq!(
        lethal.pools.life, 0.0,
        "recovery cannot revive a fully reserved pool"
    );
}

#[test]
fn widow_keeps_skill_and_permanent_reservations_and_maximum_life_distinct() {
    for equipped in [false, true] {
        let mut mods = if equipped { widow_mods() } else { vec![] };
        mods.extend([
            Modifier::number("LifeReservedPercent", ModType::Inc, 20.0),
            Modifier::number("LifeReservationEfficiency", ModType::Inc, 100.0),
            Modifier::number("ExtraLifeReserved", ModType::Base, 25.0),
        ]);
        let mut env = player_with(
            ActorBaseStats {
                life: 1000.0,
                ..Default::default()
            },
            mods,
        );
        perform(&mut env).unwrap();
        let out = &env.player.output;
        assert_eq!(out.life, 1000.0);
        // Skill reservation = 200/2; permanent reservation = 250, unscaled.
        assert_eq!(out.life_reserved, 350.0);
        assert_eq!(out.life_unreserved, 650.0);
        assert_eq!(out.life_recoverable, 650.0);
        assert_eq!(out.physical_max_hit, 650.0);
        assert_eq!(out.ehp_terms.as_ref().unwrap().total_pool[0], 650.0);
        assert_eq!(out.limit_views.life_permanent_reserved, 25.0);
        assert_eq!(out.limit_views.life_cancellable_reservation, 75.0);

        if equipped {
            let (mut pools, mut ctx) = widow_pools(out.life);
            ctx.life_unreserved = out.life_unreserved;
            pools.life = out.life_recoverable;
            let after = reduce_pools(
                &pools,
                &TypedDamage {
                    physical: 200.0,
                    ..Default::default()
                },
                &ctx,
            );
            assert_eq!(
                after.pools.life_reserved_by_damage, 200.0,
                "efficiency is skill-only"
            );
            assert_eq!(after.pools.life_recovery_cap(out.life_unreserved), 450.0);
        }
    }
}

#[test]
fn widow_reserves_only_damage_after_energy_shield_and_mind_over_matter() {
    let (mut pools, mut ctx) = widow_pools(1000.0);
    pools.energy_shield = 300.0;
    pools.mana = 200.0;
    ctx.mom_shared = 50.0;
    let after = reduce_pools(
        &pools,
        &TypedDamage {
            physical: 500.0,
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(after.pools.energy_shield, 0.0);
    assert_eq!(after.pools.mana, 100.0);
    assert_eq!(after.pools.life, 900.0);
    assert_eq!(after.pools.life_reserved_by_damage, 100.0);
    let next = reduce_pools(
        &after.pools,
        &TypedDamage {
            physical: 500.0,
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(next.pools.mana, 0.0);
    assert_eq!(next.pools.life, 500.0);
    assert_eq!(next.pools.life_reserved_by_damage, 500.0);

    // PoE2 chaos consumes twice as much ES, rather than bypassing it.
    let chaos = reduce_pools(
        &pools,
        &TypedDamage {
            chaos: 200.0,
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(chaos.pools.energy_shield, 0.0);
    assert_eq!(chaos.pools.mana, 175.0);
    assert_eq!(chaos.pools.life_reserved_by_damage, 25.0);
}

#[test]
fn widow_chaos_inoculation_and_bypass_do_not_create_extra_life() {
    let mut mods = widow_mods();
    mods.extend(crate::support::parse_mod("Maximum Life is 1").unwrap().mods);
    let mut env = player_with(
        ActorBaseStats {
            life: 1000.0,
            energy_shield: 300.0,
            ..Default::default()
        },
        mods,
    );
    perform(&mut env).unwrap();
    let out = &env.player.output;
    assert_eq!(out.life, 1.0);
    assert_eq!(out.life_recoverable, 1.0);
    assert_eq!(out.physical_max_hit, 301.0);
    assert!(out.chaos_max_hit.is_infinite());

    let (mut pools, mut ctx) = widow_pools(1.0);
    pools.energy_shield = 300.0;
    let hit = TypedDamage {
        physical: 1.0,
        ..Default::default()
    };
    assert_eq!(
        reduce_pools(&pools, &hit, &ctx)
            .pools
            .life_reserved_by_damage,
        0.0
    );
    ctx.es_bypass_by_type[0] = 100.0;
    let after = reduce_pools(&pools, &hit, &ctx);
    assert_eq!(after.pools.energy_shield, 300.0);
    assert_eq!(after.pools.life_reserved_by_damage, 1.0);
    assert_eq!(after.pools.life, 0.0);
}

#[test]
fn widow_hit_only_defences_do_not_inflate_damage_over_time_pool() {
    let mut mods = widow_mods();
    mods.extend([
        Modifier::number("GuardAbsorbRate", ModType::Base, 100.0),
        Modifier::number("GuardAbsorbLimit", ModType::Base, 400.0),
    ]);
    let mut env = player_with(
        ActorBaseStats {
            life: 1000.0,
            ..Default::default()
        },
        mods,
    );
    perform(&mut env).unwrap();
    let out = &env.player.output;
    assert_eq!(out.physical_max_hit, 1400.0);
    assert_eq!(out.ehp_terms.as_ref().unwrap().total_pool[0], 1000.0);
    let (mut pools, ctx) = widow_pools(1000.0);
    pools.guard_shared = 400.0;
    pools.guard_shared_rate = 100.0;
    let after = reduce_pools(
        &pools,
        &TypedDamage {
            physical: 500.0,
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(after.pools.life_reserved_by_damage, 100.0);
    assert_eq!(
        after.recoupable_by_type[0], 500.0,
        "reservation still comes from damage taken"
    );
}

/// Naive per-hit path (no recursive acceleration): same semantics as the vendor's main
/// loop but with iterationMultiplier fixed at 1, still applying the overkill fractional
/// fold at the end. Serves as the comparison baseline for accelerated-path equivalence.
fn naive_hits_to_die(damage_in: &TypedDamage, pools_full: &PoolState, ctx: &PoolCtx) -> f64 {
    let per_hit = damage_in.total();
    if per_hit <= 0.0 {
        return f64::INFINITY;
    }
    let mut pool = pools_full.clone();
    let mut hits = 0.0;
    let mut last_overkill = 0.0;
    // The cap is far larger than what ehp_calc_max_iterations covers, ensuring the
    // naive path never gets truncated.
    for _ in 0..100_000 {
        if pool.life <= 0.0 {
            break;
        }
        let after = reduce_pools(&pool, damage_in, ctx);
        last_overkill = after.overkill;
        pool = after.pools;
        hits += 1.0;
    }
    if pool.life <= 0.0 {
        hits -= last_overkill / per_hit;
    }
    hits
}

/// Recovery on block (vendor CalcDefence.lua:2144-2164 `GainWhenHit`): every survived
/// hit restores `LifeWhenHit`, capped at the full pool. Numbers from the PoB2 oracle
/// on the smith fixture with "Recover 500 Life when you Block" at 20.25% average
/// block: 3090 life, 132.68 per mitigated hit, 101.25 recovered per hit.
/// Hand calc: hit 1 leaves 3058.57 (the cap never binds afterwards), each later
/// hit nets −31.43, hit 95 leaves 104.15, hit 96 kills with 28.53 overkill:
/// 96 − 28.53 / 132.68 = 95.785 (oracle NumberOfMitigatedDamagingHits 95.787).
#[test]
fn hits_to_die_recovers_on_block_between_hits() {
    let pools = PoolState {
        life: 3090.0,
        ..Default::default()
    };
    let ctx = PoolCtx {
        max_life: 3090.0,
        ..Default::default()
    };
    let hit = TypedDamage {
        physical: 132.68,
        ..Default::default()
    };
    let params = EhpLoopParams {
        gain: GainWhenHit {
            life: 101.25,
            ..Default::default()
        },
        ..EhpLoopParams::from_constants(&RuntimeConstants::default(), true)
    };

    let hits = number_of_hits_to_die(&hit, &pools, &ctx, &params);

    assert!((hits - 95.785).abs() < 0.01, "hits = {hits}");
}

// Enemy incoming damage placeholder (ConfigOptions.lua:1982-1996)

/// Hand-computed pinned value: `monsterDamageTable[82] = 353.67` (monster_scaling.json).
/// Pinnacle (DPSMult = 8/4.4): round(353.67 × 1.5 × 8/4.4) = round(964.55) = 965;
/// chaos = round(965 / 2.5) = 386. None (1/4.4): round(120.57) = 121, chaos 48.
#[test]
fn enemy_damage_placeholder_matches_vendor_formula() {
    // Arrange
    let constants = crate::support::test_constants();

    // Act
    let pinnacle = enemy_damage_placeholder(&constants, 82, EnemyTier::Pinnacle);
    let none = enemy_damage_placeholder(&constants, 82, EnemyTier::None);

    // Assert
    assert_eq!(pinnacle.physical, 965.0);
    assert_eq!(pinnacle.fire, 965.0);
    assert_eq!(pinnacle.cold, 965.0);
    assert_eq!(pinnacle.lightning, 965.0);
    assert_eq!(pinnacle.chaos, 386.0);
    assert_eq!(none.physical, 121.0);
    assert_eq!(none.chaos, 48.0);
}

// numberOfHitsToDie (CalcDefence.lua:2979-3145)

/// Pure life-pool exact division: 1000 life / 100 per hit = 10 hits (overkill 0, no
/// fractional fold).
#[test]
fn hits_to_die_exact_division_on_pure_life() {
    // Arrange
    let pools = PoolState {
        life: 1000.0,
        ..Default::default()
    };
    let ctx = PoolCtx {
        max_life: 1000.0,
        ..Default::default()
    };
    let hit = TypedDamage {
        physical: 100.0,
        ..Default::default()
    };

    // Act
    let hits = number_of_hits_to_die(&hit, &pools, &ctx, &default_params());

    // Assert
    assert!((hits - 10.0).abs() < 1e-9, "hits = {hits}");
}

/// Overkill fractional fold (:3133-3135): 1000 life / 300 per hit → 4 hits overflow by
/// 200 → numHits = 4 − 200/300 = 3.3333… (hand-computed).
#[test]
fn hits_to_die_overkill_fractional_fold() {
    // Arrange
    let pools = PoolState {
        life: 1000.0,
        ..Default::default()
    };
    let ctx = PoolCtx {
        max_life: 1000.0,
        ..Default::default()
    };
    let hit = TypedDamage {
        physical: 300.0,
        ..Default::default()
    };

    // Act
    let hits = number_of_hits_to_die(&hit, &pools, &ctx, &default_params());

    // Assert
    assert!((hits - (4.0 - 200.0 / 300.0)).abs() < 1e-9, "hits = {hits}");
}

/// Zero incoming damage → ∞ (:2060-2064). Runic Ward is a finite pool spent
/// after life reaches 1 (:659-676), so a hit smaller than the ward is still lethal
/// eventually: 1000 life + 500 ward at 300 per hit dies on the fifth hit.
#[test]
fn hits_to_die_zero_damage_and_ward_pool() {
    // Arrange
    let pools = PoolState {
        life: 1000.0,
        ward: 500.0,
        ..Default::default()
    };
    let ctx = PoolCtx {
        max_life: 1000.0,
        ..Default::default()
    };

    // Act / Assert: zero incoming damage.
    let zero = TypedDamage::default();
    assert!(number_of_hits_to_die(&zero, &pools, &ctx, &default_params()).is_infinite());
    // Act / Assert: ward extends the pool to 1500, 300 per hit → exactly 5 hits.
    let small = TypedDamage {
        fire: 300.0,
        ..Default::default()
    };
    let hits = number_of_hits_to_die(&small, &pools, &ctx, &default_params());
    assert!((hits - 5.0).abs() < 1e-9, "hits = {hits}");
}

#[test]
fn enemy_critical_damage_uses_incoming_hit_flags() {
    // Desensitisation (28267) changes the enemy's critical damage bonus;
    // Controlling Magic (13823) separately changes its critical chance.
    let mut mods =
        crate::support::parse_mod("Hits against you have 25% reduced Critical Damage Bonus")
            .unwrap()
            .mods;
    mods.extend(
        crate::support::parse_mod("Hits have 25% reduced Critical Hit Chance against you")
            .unwrap()
            .mods,
    );
    for flags in [
        ModFlags::NONE,
        ModFlags::DOT,
        ModFlags::SPELL,
        ModFlags::ATTACK,
    ] {
        let mut env = player_with(
            ActorBaseStats {
                life: 1000.0,
                ..Default::default()
            },
            mods.clone(),
        );
        env.cfg.flags = flags;
        env.cfg.mode_effective = true;
        env.enemy.mod_db.add_list([
            Modifier::number("EnemyPhysicalDamage", ModType::Override, 1000.0),
            Modifier::number("EnemyCritChance", ModType::Override, 100.0),
            Modifier::number("EnemyCritDamage", ModType::Override, 40.0),
            // The player's spell/attack flags cannot select the type of
            // enemy hit. Only the untyped hit reduction above applies.
            Modifier::number("CriticalStrikeMultiplier", ModType::Inc, -50.0)
                .with_flags(ModFlags::SPELL),
        ]);
        perform(&mut env).unwrap();
        let out = &env.player.output;
        // 100% * 0.75 chance, 40% * 0.75 bonus: 1000 * (1 + .75*.30).
        assert_eq!(out.enemy_crit_chance, 75.0);
        assert!(
            (out.ehp_terms.as_ref().unwrap().enemy_damage[0] - 1225.0).abs() < 1e-9,
            "{flags:?}: {:?}",
            out.ehp_terms.as_ref().unwrap().enemy_damage,
        );
    }
}

#[test]
fn loss_prevention_exhausts_life_exactly_without_roundoff_survival() {
    let pools = PoolState {
        life: 1000.32,
        ..Default::default()
    };
    for below_half in [0.0, 50.0] {
        let ctx = PoolCtx {
            max_life: pools.life,
            prevented_life_loss: 25.0,
            life_loss_below_half_prevented: below_half,
            ..Default::default()
        };
        let capacity = pobr_calc::calc::life_hit_pool_with_loss_prevention(
            pools.life, pools.life, 25.0, below_half,
        );
        for damage in [capacity, capacity + 100.0] {
            let hit = TypedDamage {
                physical: damage,
                ..Default::default()
            };
            let after = reduce_pools(&pools, &hit, &ctx);
            assert_eq!(after.pools.life, 0.0);
            assert!(
                (after.overkill - (damage - capacity)).abs() < 1e-9,
                "{below_half}% below-half prevention: {after:?}",
            );
            let lost: f64 = after
                .resources_lost
                .iter()
                .filter(|(_, layer, _)| *layer == "life")
                .map(|(_, _, amount)| amount)
                .sum();
            assert!((lost - pools.life).abs() < 1e-9);
            let params = EhpLoopParams {
                gain: GainWhenHit {
                    life: pools.life,
                    ..Default::default()
                },
                ..default_params()
            };
            assert!(
                (number_of_hits_to_die(&hit, &pools, &ctx, &params) - capacity / damage).abs()
                    < 1e-9,
                "a lethal hit cannot recover Life from a floating-point remainder",
            );
        }
        // Genuine sub-point Life is still alive; no epsilon or rounding is
        // used to decide death.
        let survives = reduce_pools(
            &pools,
            &TypedDamage {
                physical: capacity - 1e-8,
                ..Default::default()
            },
            &ctx,
        );
        assert!(survives.pools.life > 0.0);
        assert_eq!(survives.overkill, 0.0);
    }
    let prevented = reduce_pools(
        &pools,
        &TypedDamage {
            physical: 1e9,
            ..Default::default()
        },
        &PoolCtx {
            max_life: pools.life,
            prevented_life_loss: 100.0,
            ..Default::default()
        },
    );
    assert_eq!(prevented.pools.life, pools.life);
}

#[test]
fn companion_damage_share_cannot_exceed_incoming_hit() {
    // Loyalty on different companions can sum past 100%. "Damage taken
    // before you" transfers the hit, never extra damage to the companion.
    for share in [50.0, 100.0, 110.0] {
        let pools = PoolState {
            life: 1000.0,
            allies: vec![pobr_calc::calc::AllyLayer {
                id: "companion",
                remaining: 10_000.0,
                mitigation_pct: share,
                damage_type: None,
            }],
            ..Default::default()
        };
        let ctx = PoolCtx {
            max_life: pools.life,
            ..Default::default()
        };
        let after = reduce_pools(
            &pools,
            &TypedDamage {
                physical: 400.0,
                fire: 600.0,
                ..Default::default()
            },
            &ctx,
        );
        let absorbed = 1000.0 * share.min(100.0) / 100.0;
        assert_eq!(after.pools.allies[0].remaining, 10_000.0 - absorbed);
        assert_eq!(after.pools.life, absorbed);
        assert_eq!(after.overkill, 0.0);
        assert_eq!(
            after.recoupable_by_type.iter().sum::<f64>(),
            1000.0 - absorbed
        );

        let expected_pool = if share < 100.0 { 2000.0 } else { 11_000.0 };
        let total_pool =
            pobr_calc::calc::extend_total_hit_pool(pools.life, DamageType::Physical, &pools, &ctx);
        assert_eq!(total_pool, expected_pool);
        let hit = TypedDamage {
            physical: 500.0,
            ..Default::default()
        };
        assert_eq!(
            number_of_hits_to_die(&hit, &pools, &ctx, &default_params()),
            expected_pool / 500.0,
        );
        let depleted = reduce_pools(
            &pools,
            &TypedDamage {
                physical: 12_000.0,
                ..Default::default()
            },
            &ctx,
        );
        assert_eq!(depleted.pools.life, 0.0);
        if share >= 100.0 {
            assert_eq!(depleted.pools.allies[0].remaining, 0.0);
            assert_eq!(depleted.overkill, 1000.0);
        }
    }
}

#[test]
fn ward_with_life_loss_prevention_absorbs_the_remaining_hit() {
    // Grasping Wounds prevents Life loss, not damage to Runic Ward. The
    // latter absorbs damage after Life reaches 1, including lethal excess.
    let pools = PoolState {
        life: 1000.0,
        ward: 500.0,
        ..Default::default()
    };
    let ctx = PoolCtx {
        max_life: 1000.0,
        prevented_life_loss: 25.0,
        ..Default::default()
    };
    let after = reduce_pools(
        &pools,
        &TypedDamage {
            physical: 1500.0,
            ..Default::default()
        },
        &ctx,
    );
    // 1332 damage costs 999 Life and defers 333; Ward takes the other 168.
    assert_eq!(after.pools.life, 1.0);
    assert_eq!(after.pools.ward, 332.0);
    assert_eq!(after.pools.life_loss_lost_over_time, 333.0);
    assert_eq!(after.overkill, 0.0);

    let mixed = reduce_pools(
        &pools,
        &TypedDamage {
            physical: 1000.0,
            fire: 500.0,
            ..Default::default()
        },
        &ctx,
    );
    assert!((mixed.pools.life - after.pools.life).abs() < 1e-9);
    assert!((mixed.pools.ward - after.pools.ward).abs() < 1e-9);
    assert_eq!(mixed.pools.life_loss_lost_over_time, 333.0);
    assert_eq!(mixed.overkill, 0.0);

    let lethal = reduce_pools(
        &after.pools,
        &TypedDamage {
            physical: 400.0,
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(lethal.pools.ward, 0.0);
    assert_eq!(lethal.pools.life, 0.0);
    assert!((lethal.overkill - (400.0 - 332.0 - 1.0 / 0.75)).abs() < 1e-9);
    assert!((lethal.pools.life_loss_lost_over_time - 1000.0 / 3.0).abs() < 1e-9);

    let hit = TypedDamage {
        physical: 100.0,
        ..Default::default()
    };
    let params = EhpLoopParams::from_constants(&RuntimeConstants::default(), true);
    let hits = number_of_hits_to_die(&hit, &pools, &ctx, &params);
    assert!(
        (hits - (1000.0 / 0.75 + 500.0) / 100.0).abs() < 1e-9,
        "{hits}"
    );
}

#[test]
fn ward_with_life_loss_prevention_respects_half_life_and_bypass() {
    let pools = PoolState {
        life: 750.0,
        ward: 500.0,
        ..Default::default()
    };
    let ctx = PoolCtx {
        max_life: 1000.0,
        life_loss_below_half_prevented: 50.0,
        ..Default::default()
    };
    let hit = TypedDamage {
        physical: 1500.0,
        ..Default::default()
    };
    let after = reduce_pools(&pools, &hit, &ctx);
    // 250 damage reaches half Life, 998 more reaches 1; Ward takes 252.
    assert_eq!(after.pools.life, 1.0);
    assert_eq!(after.pools.ward, 248.0);
    assert_eq!(after.pools.life_below_half_loss_lost_over_time, 499.0);
    assert_eq!(after.overkill, 0.0);

    let bypass = reduce_pools(
        &pools,
        &hit,
        &PoolCtx {
            ward_bypass: 100.0,
            ..ctx.clone()
        },
    );
    assert_eq!(bypass.pools.life, 0.0);
    assert_eq!(bypass.pools.ward, 500.0);
    assert_eq!(bypass.overkill, 250.0);

    let fractional = reduce_pools(
        &PoolState {
            life: 0.5,
            ward: 100.0,
            ..Default::default()
        },
        &TypedDamage {
            physical: 10.0,
            ..Default::default()
        },
        &ctx,
    );
    assert_eq!(fractional.pools.life, 0.5, "damage must not restore Life");
    assert_eq!(fractional.pools.ward, 90.0);
    assert_eq!(fractional.pools.life_below_half_loss_lost_over_time, 0.0);
}

/// Accelerated path vs. naive per-hit path equivalence (Track F test plan; acceleration
/// is just a step-skipping optimization, so results must match for pool shapes that
/// drain linearly). Covers three pool shapes:
/// (1) life+ES (single damage type, layered linear drain); (2) MoM 30%; (3) guard
/// proportional absorption layer.
#[test]
fn accelerated_path_matches_naive_per_hit_path() {
    let params = default_params();

    // (1) life + ES (single physical type: layered pool with linear drain, step-skip
    // and per-hit values are equal).
    let pools_a = PoolState {
        life: 1200.0,
        energy_shield: 800.0,
        ..Default::default()
    };
    let ctx_a = PoolCtx {
        max_life: 1200.0,
        ..Default::default()
    };
    let hit_a = TypedDamage {
        physical: 90.0,
        ..Default::default()
    };

    // (2) MoM 30% (:602-609).
    let pools_b = PoolState {
        life: 1000.0,
        mana: 600.0,
        ..Default::default()
    };
    let ctx_b = PoolCtx {
        max_life: 1000.0,
        mom_shared: 30.0,
        ..Default::default()
    };
    let hit_b = TypedDamage {
        fire: 130.0,
        ..Default::default()
    };

    // (3) shared guard 20% proportional absorption (:563-568).
    let pools_c = PoolState {
        life: 900.0,
        guard_shared: 400.0,
        guard_shared_rate: 20.0,
        ..Default::default()
    };
    let ctx_c = PoolCtx {
        max_life: 900.0,
        ..Default::default()
    };
    let hit_c = TypedDamage {
        physical: 75.0,
        lightning: 40.0,
        ..Default::default()
    };

    for (pools, ctx, hit) in [
        (&pools_a, &ctx_a, &hit_a),
        (&pools_b, &ctx_b, &hit_b),
        (&pools_c, &ctx_c, &hit_c),
    ] {
        // Act
        let fast = number_of_hits_to_die(hit, pools, ctx, &params);
        let naive = naive_hits_to_die(hit, pools, ctx);

        // Assert
        assert!(
            (fast - naive).abs() < 1e-6,
            "accelerated {fast} != naive {naive} (hit = {hit:?})"
        );
    }
}

/// Bounds for the step-skip **approximation** with mixed types + double ES drain: the
/// vendor's acceleration merges multiple hits into one big hit (:3105-3119), and chaos's
/// double ES drain (:582) means the "chaos hits ES first within a hit" ordering changes
/// once merged — the vendor itself accepts this approximation (PoB2 parity treats the
/// accelerated value as authoritative). Pins: deviation from the naive path is bounded
/// (<10%), and the accelerated value never overestimates survivability (never exceeds
/// the naive value + ε).
#[test]
fn accelerated_path_bounded_deviation_on_mixed_chaos_es() {
    // Arrange: chaos double ES drain + physical mix (the worst-case shape for
    // step-skipping across the ES→life boundary).
    let pools = PoolState {
        life: 1200.0,
        energy_shield: 800.0,
        ..Default::default()
    };
    let ctx = PoolCtx {
        max_life: 1200.0,
        ..Default::default()
    };
    let hit = TypedDamage {
        physical: 90.0,
        chaos: 60.0,
        ..Default::default()
    };

    // Act
    let fast = number_of_hits_to_die(&hit, &pools, &ctx, &default_params());
    let naive = naive_hits_to_die(&hit, &pools, &ctx);

    // Assert: hand-computed vendor semantics give fast = 10.9667, naive = 11.7333
    // (deviation ~6.5%).
    assert!(
        (fast - naive).abs() / naive < 0.10,
        "fast {fast} vs naive {naive}"
    );
    assert!(
        fast <= naive + 1e-9,
        "the fast path should not overestimate survivability: {fast} > {naive}"
    );
}

// taken_hit_per_type (panel path :2171-2444)

/// Neutral snapshot identity: identity shift, multiplier 1 → TakenHit = raw incoming
/// damage, panel DR = 0.
#[test]
fn taken_hit_per_type_neutral_identity() {
    // Arrange
    let mit = MitigationCtx::default();
    let damage = TypedDamage {
        physical: 800.0,
        fire: 500.0,
        ..Default::default()
    };

    // Act
    let (taken, dr) = taken_hit_per_type(&damage, &mit);

    // Assert
    assert_eq!(taken.physical, 800.0);
    assert_eq!(taken.fire, 500.0);
    assert_eq!(taken.chaos, 0.0);
    assert_eq!(dr, [0.0; 5]);
}

/// Resistance + armour mitigation (:2402-2409/:2442): fire resist 75%, physical
/// effArmour 2000 vs. 1000 incoming → armour DR = round(2000/(2000+10×1000)×100) =
/// round(16.67) = **17%** (vendor `calcs.armourReduction` rounds, Common.lua
/// round=floor(x+0.5)) → physical taken = 1000 × (1−0.17) = 830; fire taken = 500 × 0.25 = 125.
#[test]
fn taken_hit_per_type_applies_resist_and_armour() {
    // Arrange
    let mut mit = MitigationCtx::default();
    mit.effective_applied_armour[0] = 2000.0;
    mit.resist_taken_multi[DamageType::Fire as usize] = 0.25;
    let damage = TypedDamage {
        physical: 1000.0,
        fire: 500.0,
        ..Default::default()
    };

    // Act
    let (taken, dr) = taken_hit_per_type(&damage, &mit);

    // Assert
    let armour_dr_pct = (2000.0_f64 / (2000.0 + 10.0 * 1000.0) * 100.0).round(); // 17
    assert!((dr[0] - armour_dr_pct).abs() < 1e-6);
    assert!((taken.physical - 1000.0 * (1.0 - armour_dr_pct / 100.0)).abs() < 1e-3);
    assert!((taken.fire - 125.0).abs() < 1e-9);
}

// max_hit_pob2 (:3540-3697)

fn max_hit_inputs<'a>(
    mit: &'a MitigationCtx,
    pools: &'a PoolState,
    ctx: &'a PoolCtx,
    pool_by_type: [f64; 5],
) -> MaxHitInputs<'a> {
    MaxHitInputs {
        mit,
        pools_full: pools,
        ctx,
        total_hit_pool: pool_by_type,
        armour_ratio: 10.0,
        smoothing_passes: 8,
    }
}

/// Closed-form branch with no armour, full conversion (:3614-3617): pool 1000, fire
/// resist 75% (resMult 0.25) → max hit = 1000 / 0.25 = 4000 (hand-computed).
#[test]
fn max_hit_simple_branch_resist_only() {
    // Arrange
    let mut mit = MitigationCtx::default();
    mit.resist_taken_multi[DamageType::Fire as usize] = 0.25;
    let pools = PoolState::default();
    let ctx = PoolCtx::default();
    let inputs = max_hit_inputs(&mit, &pools, &ctx, [1000.0; 5]);

    // Act
    let hit = max_hit_pob2(DamageType::Fire, &inputs, 1.0);

    // Assert
    assert_eq!(hit, 4000.0);
}

/// Self-consistency of the physical quadratic branch (:3620-3641): the solved RAW,
/// substituted back through the takenHit chain, should exactly equal TotalHitPool
/// (the self-consistency condition given that armour DR varies with hit size; floor
/// introduces <1 error).
#[test]
fn max_hit_quadratic_is_self_consistent_with_taken_hit() {
    // Arrange: effArmour 3000, pool 2000, no flat DR/overwhelm.
    let mut mit = MitigationCtx::default();
    mit.effective_applied_armour[0] = 3000.0;
    let pools = PoolState::default();
    let ctx = PoolCtx::default();
    let inputs = max_hit_inputs(&mit, &pools, &ctx, [2000.0; 5]);

    // Act
    let raw = max_hit_pob2(DamageType::Physical, &inputs, 1.0);

    // Assert: substituting back, taken = RAW × (1 − armour/(armour + 10×RAW)) should
    // ≈ pool (floor tolerance ≤ 2).
    let armour_dr = 3000.0 / (3000.0 + 10.0 * raw);
    let taken_back = raw * (1.0 - armour_dr);
    assert!(
        (taken_back - 2000.0).abs() < 2.0,
        "raw = {raw}, taken_back = {taken_back}"
    );
}

/// Taken multiplier 0 (equivalent to ChaosDamageTaken MORE −100) → immune, max hit = ∞.
#[test]
fn max_hit_zero_taken_multi_is_immune() {
    // Arrange
    let mut mit = MitigationCtx::default();
    mit.after_reduction_multi[DamageType::Chaos as usize] = 0.0;
    let pools = PoolState::default();
    let ctx = PoolCtx::default();
    let inputs = max_hit_inputs(&mit, &pools, &ctx, [1000.0; 5]);

    // Act / Assert
    assert!(max_hit_pob2(DamageType::Chaos, &inputs, 1.0).is_infinite());
}

/// No-armour full-conversion max hit must invert `taken_hit_from_damage`
/// (`(raw * convert * dr_multi + taken_flat) * total_taken_multi = total_pool`)
/// across positive/negative `taken_flat`, `dr_multi < 1`, `total_taken_multi != 1`,
/// lethal flat (`raw == 0.0`), and `dr_multi <= 0.0`.
#[test]
fn max_hit_no_armour_taken_flat_round_trips_with_taken_hit() {
    use pobr_calc::calc::taken_hit_from_damage;

    let pools = PoolState::default();
    let ctx = PoolCtx::default();
    let pool = 1000.0;
    let fire = DamageType::Fire as usize;

    // Positive & negative taken_flat with resist/flat DR and after-reduction multiplier != 1.
    for (resist_mult, flat_dr, taken_flat, after_mult, expected_raw) in [
        // (1000 / 2.0 - 100) / 0.5 = 800
        (0.5, 0.0, 100.0, 2.0, 800.0),
        // (1000 / 2.0 - (-100)) / 0.5 = 1200
        (0.5, 0.0, -100.0, 2.0, 1200.0),
        // dr_multi = 0.25 * (1 - 0.2) = 0.2; (1000 / 1.25 - 50) / 0.2 = 3750
        (0.25, 20.0, 50.0, 1.25, 3750.0),
        // dr_multi = 0.5 * (1 - 0.5) = 0.25; (1000 / 0.8 - (-250)) / 0.25 = 6000
        (0.5, 50.0, -250.0, 0.8, 6000.0),
    ] {
        let mut mit = MitigationCtx::default();
        mit.resist_taken_multi[fire] = resist_mult;
        mit.flat_dr_pct[fire] = flat_dr;
        mit.taken_flat[fire] = taken_flat;
        mit.after_reduction_multi[fire] = after_mult;
        let inputs = max_hit_inputs(&mit, &pools, &ctx, [pool; 5]);

        let raw = max_hit_pob2(DamageType::Fire, &inputs, 1.0);
        assert_eq!(
            raw, expected_raw,
            "resist_mult={resist_mult}, flat_dr={flat_dr}, taken_flat={taken_flat}, after_mult={after_mult}"
        );
        let (taken, _) = taken_hit_from_damage(raw, DamageType::Fire, &mit);
        assert_eq!(taken, pool, "round-trip taken damage must equal pool");
    }

    // Lethal flat damage alone depletes pool -> raw max hit is 0.0.
    let mut lethal_mit = MitigationCtx::default();
    lethal_mit.resist_taken_multi[fire] = 0.5;
    lethal_mit.taken_flat[fire] = 600.0;
    lethal_mit.after_reduction_multi[fire] = 2.0; // 600 * 2 = 1200 >= 1000
    let lethal_inputs = max_hit_inputs(&lethal_mit, &pools, &ctx, [pool; 5]);
    assert_eq!(max_hit_pob2(DamageType::Fire, &lethal_inputs, 1.0), 0.0);

    // dr_multi <= 0.0 (100% resistance): non-lethal flat -> ∞, lethal flat -> 0.0.
    for (taken_flat, after_mult, expect_lethal) in [
        (0.0, 1.0, false),
        (100.0, 2.0, false), // 200 < 1000
        (-50.0, 2.0, false), // 0 < 1000
        (500.0, 2.0, true),  // 1000 >= 1000
        (600.0, 2.0, true),  // 1200 >= 1000
    ] {
        let mut immune_mit = MitigationCtx::default();
        immune_mit.resist_taken_multi[fire] = 0.0;
        immune_mit.taken_flat[fire] = taken_flat;
        immune_mit.after_reduction_multi[fire] = after_mult;
        let immune_inputs = max_hit_inputs(&immune_mit, &pools, &ctx, [pool; 5]);
        let raw = max_hit_pob2(DamageType::Fire, &immune_inputs, 1.0);
        if expect_lethal {
            assert_eq!(raw, 0.0, "taken_flat={taken_flat}, after_mult={after_mult}");
        } else {
            assert!(
                raw.is_infinite(),
                "expected ∞ for taken_flat={taken_flat}, after_mult={after_mult}, got {raw}"
            );
        }
    }
}

// not-hit layer (:2015-2026)

/// Four-way NotHit composition: evade 30% + avoidAll 20% →
/// melee NotHit = 100 − 0.7 × 0.8 × 100 = 44% (hand-computed);
/// projectile also multiplies by avoidProj 10% → 100 − 0.7 × 0.8 × 0.9 × 100 = 49.6%.
#[test]
fn not_hit_suite_combines_evade_and_avoidance() {
    // Arrange
    let out = pobr_calc::calc::OutputTable {
        melee_evade_chance: 30.0,
        projectile_evade_chance: 30.0,
        spell_evade_chance: 0.0,
        spell_projectile_evade_chance: 0.0,
        avoid_all_damage_from_hits: 20.0,
        avoid_projectile_damage: 10.0,
        ..Default::default()
    };

    // Act
    let nh = not_hit_suite(&out);

    // Assert
    assert!((nh.melee - 44.0).abs() < 1e-9);
    assert!((nh.projectile - 49.6).abs() < 1e-9);
    assert!((nh.spell - 20.0).abs() < 1e-9);
    assert!((nh.spell_projectile - 28.0).abs() < 1e-9);
    assert!((nh.average - (44.0 + 49.6 + 20.0 + 28.0) / 4.0).abs() < 1e-9);
}

// End to end: perform dual-run invariant + new field outputs

#[test]
fn sorcery_ward_uses_the_same_cap_for_hit_pool_max_hit_and_ehp() {
    use pobr_rules::rules::skill_stats::{BuffSkill, SORCERY_WARD, player_buff_modifiers};

    for (modern, expected) in [(false, 6_400.0), (true, 6_000.0)] {
        let mut mods = player_buff_modifiers(
            "aegis_unique_shield_max_value_from_%_armour_evasion",
            30.0,
            BuffSkill::default(),
        )
        .unwrap();
        mods.push(Modifier::flag("CannotEvade"));
        let mut env = player_with(
            ActorBaseStats {
                life: 1_000.0,
                armour: 18_000.0,
                ..Default::default()
            },
            mods,
        );
        env.cfg.conditions.insert(SORCERY_WARD.into(), true);
        std::sync::Arc::make_mut(&mut env.cfg.constants).poe_1_0_enemy_rules = modern;
        env.enemy.mod_db.add_list([
            Modifier::number("EnemyFireDamage", ModType::Base, 10_000.0),
            Modifier::flag("NeverCrit"),
        ]);
        perform(&mut env).unwrap();

        let out = &env.player.output;
        let terms = out.ehp_terms.as_ref().unwrap();
        assert_eq!(terms.total_hit_pool[DamageType::Fire as usize], expected);
        assert_eq!(terms.total_hit_pool[DamageType::Chaos as usize], 1_000.0);
        assert_eq!(out.fire_max_hit, expected);
        assert_eq!(out.total_ehp, expected);
    }
}

fn defiance_env(roll: u8, hit: f64, energy_shield: f64, mut mods: Vec<Modifier>) -> Env {
    if roll > 0 {
        let parsed = crate::support::parse_mod(&format!(
            "Recover {roll}% of Missing Life before being Hit by an Enemy"
        ))
        .unwrap();
        assert!(parsed.unparsed.is_none());
        mods.extend(parsed.mods);
    }
    mods.push(Modifier::flag("CannotEvade"));
    let mut env = player_with(
        ActorBaseStats {
            life: 1000.0,
            energy_shield,
            ..Default::default()
        },
        mods,
    );
    env.enemy.mod_db.add_list([
        Modifier::number("EnemyPhysicalDamage", ModType::Base, hit),
        Modifier::number("EnemyHitCategory", ModType::Override, 2.0),
        Modifier::flag("NeverCrit"),
    ]);
    env
}

#[test]
fn defiance_of_destiny_recovers_actual_missing_life_before_enemy_hits() {
    let run = |roll, hit, low_life, mods| {
        let mut env = defiance_env(roll, hit, 0.0, mods);
        env.cfg.assume_low_life = low_life;
        perform(&mut env).unwrap();
        env.player.output
    };

    let unequipped = run(0, 450.0, false, vec![]);
    let low_roll = run(20, 450.0, false, vec![]);
    let high_roll = run(30, 450.0, false, vec![]);
    assert_eq!(unequipped.total_ehp, 1000.0);
    // At 20%, the first two hits leave 550 and 190 Life. The third
    // starts at 352 Life and kills. At 30%, the hit remainders are
    // 550, 235 and 14.5, and the fourth hit starts at 310.15 Life.
    assert_eq!(low_roll.total_ehp, 1252.0);
    assert_eq!(high_roll.total_ehp, 1660.15);
    assert_eq!(high_roll.life_recoverable, unequipped.life_recoverable);
    assert_eq!(
        high_roll.life_regen_recovery,
        unequipped.life_regen_recovery
    );
    assert_eq!(high_roll.physical_max_hit, unequipped.physical_max_hit);
    assert_eq!(run(30, 1200.0, false, vec![]).total_ehp, 1000.0);
    // The Low Life snapshot caps recovery at 350. Two hits leave 175
    // and 52.5, and the third starts at 141.75 and kills.
    assert_eq!(run(30, 175.0, true, vec![]).total_ehp, 491.75);
    assert_eq!(run(30, 450.0, false, widow_mods()).total_ehp, 1000.0);
    for flag in ["CannotGainLife", "CannotRecoverLifeOutsideLeech"] {
        let disabled = run(30, 450.0, false, vec![Modifier::flag(flag)]);
        assert_eq!(disabled.total_ehp, unequipped.total_ehp, "{flag}");
    }
    let sustained = run(30, 250.0, false, vec![]);
    assert!(sustained.number_of_damaging_hits.is_infinite());
    assert!(sustained.number_of_mitigated_hits.is_infinite());
    assert!(sustained.total_ehp.is_infinite());
}

#[test]
fn defiance_of_destiny_simulates_beyond_a_long_shield_drain() {
    let mut sustained = defiance_env(30, 1.0, 1100.0, vec![]);
    perform(&mut sustained).unwrap();
    assert!(
        sustained
            .player
            .output
            .number_of_damaging_hits
            .is_infinite()
    );
    assert!(sustained.player.output.total_ehp.is_infinite());

    // ES consumes 1100 full hits and the first 125 damage of hit 1101.
    // Hits 1101–1103 leave 675, 322.5, and 75.75 Life. The lethal hit
    // starts at 353.025, and recoup sees its full damage.
    let mut finite = defiance_env(30, 450.0, 495_125.0, vec![]);
    perform(&mut finite).unwrap();
    assert_eq!(finite.player.output.total_ehp, 496_703.025);
    assert_eq!(
        finite.player.output.ehp_terms.unwrap().recoupable_total,
        1104.0 * 450.0
    );
}

#[test]
fn defiance_of_destiny_outlasts_a_large_mana_pool_against_small_hits() {
    let hit = TypedDamage {
        physical: 1.0,
        ..Default::default()
    };
    let pools = PoolState {
        life: 1000.0,
        mana: 1_000_000.0,
        ..Default::default()
    };
    let ctx = PoolCtx {
        max_life: 1000.0,
        mom_shared: 50.0,
        ..Default::default()
    };
    let params = EhpLoopParams {
        life_recovery_before_hit: 0.30,
        ..default_params()
    };
    assert!(number_of_hits_to_die(&hit, &pools, &ctx, &params).is_infinite());

    // At 100% Mind over Matter, 4096 full hits drain Mana. The next two
    // hits leave 500 and 150 Life. The last starts at 405 before overkill.
    let hit = TypedDamage {
        physical: 500.0,
        ..Default::default()
    };
    let pools = PoolState {
        mana: 2_048_000.0,
        ..pools
    };
    let ctx = PoolCtx {
        mom_shared: 100.0,
        ..ctx
    };
    let hits = number_of_hits_to_die(&hit, &pools, &ctx, &params);
    assert!((hits - 4098.81).abs() < 1e-8, "{hits}");
}

#[test]
fn defiance_of_destiny_folds_random_block_into_attempts() {
    let mut env = defiance_env(
        30,
        400.0,
        0.0,
        vec![
            Modifier::number("ShieldBlockChance", ModType::Base, 50.0),
            Modifier::number("LifeOnBlock", ModType::Base, 100.0),
        ],
    );
    perform(&mut env).unwrap();
    let out = env.player.output;
    assert_eq!(out.effective_block_chance, 50.0);
    // The unblocked hits leave 600, 320, and 124 Life. Hit four starts
    // at 386.8 and kills, for 3.967 hit-equivalents before accounting for block.
    assert!((out.number_of_damaging_hits - 3.967).abs() < 1e-9);
    assert!((out.number_of_mitigated_hits - 7.934).abs() < 1e-9);
    assert_eq!(out.total_ehp, 3173.6);
}

/// End to end (setup_enemy injects the placeholder → perform): all new fields are
/// produced, and the F-3 switchover invariant holds — canonical `total_ehp` ==
/// `total_ehp_pob2`.
#[test]
fn perform_fills_pob2_ehp_fields_with_enemy() {
    // Arrange
    let base = ActorBaseStats {
        life: 2000.0,
        mana: 500.0,
        armour: 1500.0,
        ..ActorBaseStats::default()
    };
    let mut env = player_with(base, vec![]);
    env.cfg = crate::support::with_game_tables(
        CalcConfig::attack().with_damage_type(DamageType::Physical),
    );
    setup_enemy(&mut env, 82, EnemyTier::Pinnacle);

    // Act
    perform(&mut env).unwrap();
    let out = &env.player.output;

    // Assert: pool-level fields.
    assert_eq!(out.life_recoverable, 2000.0);
    assert_eq!(out.energy_shield_recovery_cap, 0.0);
    // Enemy incoming damage (Pinnacle@82 placeholder: 965×4 + 386 = 4246, hand-computed
    // from the pinned values above).
    assert_eq!(out.total_enemy_damage_in, 965.0 * 4.0 + 386.0);
    // Hits-to-die / new-parity EHP / new max hit are all produced as positive, finite values.
    assert!(out.number_of_damaging_hits.is_finite() && out.number_of_damaging_hits > 0.0);
    assert!(out.number_of_mitigated_hits >= out.number_of_damaging_hits - 1e-9);
    assert!(out.total_ehp_pob2 > 0.0 && out.total_ehp_pob2.is_finite());
    assert!(out.physical_max_hit_pob2 > 0.0);
    assert!(out.chaos_max_hit_pob2 > 0.0);
    // Panel physical damage reduction (armour 1500 vs. incoming → DR > 0).
    assert!(out.physical_damage_reduction > 0.0);

    // F-3 parity switchover: canonical `total_ehp` = the new parity value
    // (`total_ehp_pob2` remains a same-value alias); the old lowest-max-hit figure
    // is kept in `total_ehp_lowest_max_hit` (not removed).
    assert_eq!(out.total_ehp, out.total_ehp_pob2);
    assert_eq!(out.physical_max_hit, out.physical_max_hit_pob2);
    assert_eq!(out.chaos_max_hit, out.chaos_max_hit_pob2);
    assert!(out.total_ehp > 0.0);
    assert!(out.total_ehp_lowest_max_hit > 0.0);
}

/// Bare Env (no setup_enemy → no incoming damage placeholder): the new pipeline
/// short-circuits neutrally — hits-to-die is ∞, `total_ehp_pob2 = 0`, and the old
/// figures are still produced as usual (backward compatible).
#[test]
fn perform_without_enemy_damage_is_neutral() {
    // Arrange
    let base = ActorBaseStats {
        life: 1000.0,
        ..ActorBaseStats::default()
    };
    let mut env = player_with(base, vec![]);

    // Act
    perform(&mut env).unwrap();
    let out = &env.player.output;

    // Assert
    assert_eq!(out.total_enemy_damage_in, 0.0);
    assert!(out.number_of_damaging_hits.is_infinite());
    assert_eq!(out.total_ehp_pob2, 0.0);
    // F-3 parity switchover: canonical total_ehp = the new parity value → 0 (neutral)
    // when there's no incoming damage; the old lowest-max-hit figure is kept in the
    // extra field (backward compatible).
    assert_eq!(out.total_ehp, 0.0);
    assert!(out.total_ehp_lowest_max_hit > 0.0);
    // The new max-hit pipeline is mathematically equivalent to the old self-consistent
    // iterative solve under neutral input (F-2 report §3.1).
    assert_eq!(out.fire_max_hit, 1000.0);
}

/// MoM build end to end: 30% MoM (DamageTakenFromManaBeforeLife BASE 30) should
/// significantly raise hits-to-die and the new-parity EHP (the mana pool is folded in).
#[test]
fn perform_mom_increases_pob2_ehp() {
    // Arrange: same base stats, run once with and once without the MoM mod.
    let base = ActorBaseStats {
        life: 1500.0,
        mana: 900.0,
        ..ActorBaseStats::default()
    };
    let mut plain = player_with(base, vec![]);
    setup_enemy(&mut plain, 82, EnemyTier::Pinnacle);
    perform(&mut plain).unwrap();

    let mut mom = player_with(
        base,
        vec![Modifier::number(
            "DamageTakenFromManaBeforeLife",
            ModType::Base,
            30.0,
        )],
    );
    setup_enemy(&mut mom, 82, EnemyTier::Pinnacle);
    perform(&mut mom).unwrap();

    // Assert: MoM raises hits-to-die and the new-parity EHP (PoB2 :602-609 / :2726-2771).
    assert!(
        mom.player.output.number_of_damaging_hits > plain.player.output.number_of_damaging_hits
    );
    assert!(mom.player.output.total_ehp_pob2 > plain.player.output.total_ehp_pob2);
}

#[test]
fn self_ignore_resistance_keeps_sheet_resist_but_ignores_resist_and_pen_in_ehp_and_dot() {
    let base = ActorBaseStats {
        life: 2000.0,
        ..ActorBaseStats::default()
    };
    let res_penalty = Modifier::number("LightningResistance", ModType::Base, -200.0);

    let mut normal = player_with(base, vec![res_penalty.clone()]);
    setup_enemy(&mut normal, 82, EnemyTier::Pinnacle);
    perform(&mut normal).unwrap();

    let mut ignored = player_with(
        base,
        vec![res_penalty, Modifier::flag("SelfIgnoreLightningResistance")],
    );
    setup_enemy(&mut ignored, 82, EnemyTier::Pinnacle);
    perform(&mut ignored).unwrap();

    // Resolved sheet resistance stays -200% (used for nearby enemies too).
    assert_eq!(ignored.player.output.lightning_resistance, -200.0);
    // Defense treats taken hit and DoT resistance as 0% (1.0x instead of 3.0x), and skips enemy pen.
    let terms = ignored.player.output.ehp_terms.as_ref().unwrap();
    let light = DamageType::Lightning as usize;
    assert_eq!(terms.resist_taken_multi[light], 1.0);
    assert_eq!(terms.enemy_pen[light], 0.0);
    assert_eq!(terms.dot_taken[light].resistance, 0.0);
    assert_eq!(terms.dot_taken[light].multiplier(), 1.0);
    assert!(
        (ignored.player.output.lightning_max_hit - 2000.0).abs() < 1e-6,
        "got {}",
        ignored.player.output.lightning_max_hit
    );
    assert!(ignored.player.output.lightning_max_hit > normal.player.output.lightning_max_hit * 2.5);
    assert!(ignored.player.output.total_ehp > normal.player.output.total_ehp);
}
