//! Regression tests for Batch 21 Group C: defence, ailments, secondary targets,
//! companions, totems, offerings, and killing-blow combat effects.

use pobr_build::{
    DataOrchestratorOptions, SessionDetailExt, calculate_with_data_session, display_value,
    parse_build,
};

use crate::test_data as data;

fn close(actual: f64, expected: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= 1e-6 * expected.abs().max(1.0),
        "{label}: expected {expected}, got {actual}"
    );
}

fn run_xml(
    xml: &str,
    mode_effective: bool,
    extra_mods: &[&str],
) -> pobr_rules::session::CompletedCalculationSession {
    let build = parse_build(xml).expect("parse synthetic build");
    let options = DataOrchestratorOptions {
        mode_effective,
        extra_modifier_texts: extra_mods.iter().map(|s| (*s).to_string()).collect(),
        ..Default::default()
    };
    calculate_with_data_session(&build, data(), &options).expect("calculate build")
}

// ---------------------------------------------------------------------------
// 1. Enemy hit damage Unlucky (The Spring Hare / Deceptive Coin / The Black Cat)
// ---------------------------------------------------------------------------

#[test]
fn unlucky_enemy_hit_damage_scales_ehp_and_max_hit_by_expected_value() {
    // Game source: The Spring Hare (11774, 20%) and Deceptive Coin (19206, 25%),
    // stat enemy_extra_damage_rolls_chance_%.
    // MonsterTypes.DamageSpread = 20 on 1,716/1,875 monster types ([0.8, 1.2] uniform):
    // E[min(X1, X2)] = (1 - variation / 3) * mean => roll_factor = 1 - p * variation / 3.
    let base_xml = |config: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>{config}</Config>
</PathOfBuilding2>"#
        )
    };
    let baseline = run_xml(&base_xml(""), true, &[]);
    let spring_hare = run_xml(
        &base_xml(""),
        true,
        &["20% chance for Damage of Enemies Hitting you to be Unlucky"],
    );
    let deceptive_coin = run_xml(
        &base_xml(""),
        true,
        &["25% chance for Damage of Enemies Hitting you to be Unlucky"],
    );
    let both = run_xml(
        &base_xml(""),
        true,
        &[
            "20% chance for Damage of Enemies Hitting you to be Unlucky",
            "25% chance for Damage of Enemies Hitting you to be Unlucky",
        ],
    );

    let base_fire = baseline.output().fire_max_hit;
    let base_ehp = baseline.output().total_ehp;
    assert!(base_fire > 0.0 && base_ehp > 0.0);

    // At default 20% spread:
    // p=0.20 => factor = 1 - 0.20 * 0.20 / 3 = 1 - 1/75
    // p=0.25 => factor = 1 - 0.25 * 0.20 / 3 = 1 - 1/60
    // p=0.45 => factor = 1 - 0.45 * 0.20 / 3 = 1 - 0.03 = 0.97
    assert!(spring_hare.output().fire_max_hit > base_fire);
    assert!(deceptive_coin.output().fire_max_hit > spring_hare.output().fire_max_hit);
    assert!(both.output().fire_max_hit > deceptive_coin.output().fire_max_hit);
    assert!(spring_hare.output().total_ehp > base_ehp);
    assert!(both.output().total_ehp > deceptive_coin.output().total_ehp);

    let expected_both_fire = (base_fire / (1.0 - 0.45 * 0.20 / 3.0)).round();
    assert!(
        (both.output().fire_max_hit - expected_both_fire).abs() <= 2.0,
        "expected ~{expected_both_fire}, got {}",
        both.output().fire_max_hit
    );

    // Explicit 0% roll variation produces fixed damage (neutral).
    let fixed = run_xml(
        &base_xml(r#"<Input name="enemyDamageRollVariation" number="0"/>"#),
        true,
        &["25% chance for Damage of Enemies Hitting you to be Unlucky"],
    );
    assert_eq!(fixed.output().fire_max_hit, base_fire);
    assert_eq!(fixed.output().total_ehp, base_ehp);

    // Wider explicit 60% roll variation strengthens expected-value reduction.
    let wide = run_xml(
        &base_xml(r#"<Input name="enemyDamageRollVariation" number="60"/>"#),
        true,
        &["25% chance for Damage of Enemies Hitting you to be Unlucky"],
    );
    assert!(wide.output().fire_max_hit > deceptive_coin.output().fire_max_hit);
}

#[test]
fn unlucky_lightning_during_charm_only_affects_lightning_when_active() {
    // Game source: The Black Cat (Grounding Charm),
    // charm_enemies_extra_damage_rolls_with_lightning_damage_during_effect.
    let build_xml = |active: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
The Black Cat
Grounding Charm
Implicits: 0
Lightning Damage of Enemies Hitting you is Unlucky during effect
</Item><Item id="2">Rarity: NORMAL
Heavy Belt
Implicits: 1
Has 1 Charm Slot
</Item><ItemSet id="1"><Slot name="Charm 1" itemId="1" active="{active}"/><Slot name="Belt" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#
        )
    };
    let off = run_xml(&build_xml(false), true, &[]);
    let on = run_xml(&build_xml(true), true, &[]);

    assert_eq!(on.output().fire_max_hit, off.output().fire_max_hit);
    assert_eq!(on.output().cold_max_hit, off.output().cold_max_hit);
    assert_eq!(on.output().physical_max_hit, off.output().physical_max_hit);
    assert_eq!(on.output().chaos_max_hit, off.output().chaos_max_hit);

    // 100% unlucky on Lightning at default 20% spread: roll_factor = 14/15 => +7.14% max hit.
    let expected_lightning = (off.output().lightning_max_hit / (14.0 / 15.0)).round();
    assert!(
        (on.output().lightning_max_hit - expected_lightning).abs() <= 2.0,
        "expected ~{expected_lightning}, got {}",
        on.output().lightning_max_hit
    );
    assert!(on.output().total_ehp > off.output().total_ehp);
}

// ---------------------------------------------------------------------------
// 2. Sprinting (Unwavering Stance, passive 14540)
// ---------------------------------------------------------------------------

#[test]
fn sprinting_movement_bonus_and_heavy_stun_buildup_respect_unwavering_stance() {
    // Game source: PassiveSkills 14540 (Unwavering Stance), 1.0.0 patch notes.
    let xml = |sprinting: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionSprinting" boolean="{sprinting}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let walking = run_xml(&xml(false), true, &["10% increased Movement Speed"]);
    let sprinting = run_xml(&xml(true), true, &["10% increased Movement Speed"]);
    let unwavering = run_xml(
        &xml(true),
        true,
        &[
            "10% increased Movement Speed",
            "Hits taken while Sprinting only cause 35% Heavy Stun buildup",
            "Movement Speed bonus from Sprinting is halved",
        ],
    );
    let cannot_sprint = run_xml(
        &xml(true),
        true,
        &["10% increased Movement Speed", "You cannot Sprint"],
    );
    let stun_immune = run_xml(
        &xml(true),
        true,
        &["Cannot be Heavy Stunned while Sprinting"],
    );

    close(
        walking.output().limit_views.movement_speed_mod,
        1.10,
        "walking ms",
    );
    close(
        sprinting.output().limit_views.movement_speed_mod,
        1.60,
        "sprinting ms (+50%)",
    );
    // Unwavering Stance halves ONLY the +50% sprint bonus (+25%), leaving +10% ordinary ms intact.
    close(
        unwavering.output().limit_views.movement_speed_mod,
        1.35,
        "halved sprint bonus",
    );
    close(
        cannot_sprint.output().limit_views.movement_speed_mod,
        1.10,
        "cannot sprint suppresses bonus",
    );

    assert_eq!(
        display_value(walking.output(), "SprintHitHeavyStunBuildup"),
        0.0
    );
    assert_eq!(
        display_value(sprinting.output(), "SprintHitHeavyStunBuildup"),
        100.0
    );
    assert_eq!(
        display_value(unwavering.output(), "SprintHitHeavyStunBuildup"),
        35.0
    );
    assert_eq!(
        display_value(cannot_sprint.output(), "SprintHitHeavyStunBuildup"),
        0.0
    );
    assert_eq!(
        display_value(stun_immune.output(), "SprintHitHeavyStunBuildup"),
        0.0
    );
}

// ---------------------------------------------------------------------------
// 3. Armour Break Duration & Armour Break Taken
// ---------------------------------------------------------------------------

#[test]
fn armour_break_duration_extends_expiry_and_taken_reduction_protects_player_armour() {
    // Game source: GameConstants.BaseBrokenArmourDurationMs = 15000 (15s),
    // armour_break_and_sundered_armour_duration_+%, armour_break_taken_+%.
    let enemy_xml = |age: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
  <Input name="conditionEnemyArmourBroken" boolean="true"/>
  {age}
</Config>
</PathOfBuilding2>"#
        )
    };
    let base_dur = run_xml(&enemy_xml(""), true, &[]);
    let inc_dur = run_xml(
        &enemy_xml(""),
        true,
        &["25% increased Armour Break Duration"],
    );
    close(
        display_value(base_dur.output(), "ArmourBreakDuration"),
        15.0,
        "base 15s duration",
    );
    close(
        display_value(inc_dur.output(), "ArmourBreakDuration"),
        18.75,
        "25% increased -> 18.75s",
    );

    // At 16 seconds elapsed: expired at base 15s, still active at 18.75s.
    let expired = run_xml(
        &enemy_xml(r#"<Input name="timeSinceEnemyArmourBreak" number="16"/>"#),
        true,
        &[],
    );
    let extended = run_xml(
        &enemy_xml(r#"<Input name="timeSinceEnemyArmourBreak" number="16"/>"#),
        true,
        &["25% increased Armour Break Duration"],
    );
    assert!(!expired.config().condition("EnemyArmourFullyBroken"));
    assert!(extended.config().condition("EnemyArmourFullyBroken"));

    // Incoming Armour Break reduces final player Armour; reduced Armour Break taken scales the loss.
    let player_xml = |incoming: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>{incoming}</Config>
</PathOfBuilding2>"#
        )
    };
    let unbroken = run_xml(&player_xml(""), true, &["+1000 to Armour"]);
    let broken = run_xml(
        &player_xml(r#"<Input name="incomingArmourBreak" number="400"/>"#),
        true,
        &["+1000 to Armour"],
    );
    let mitigated = run_xml(
        &player_xml(r#"<Input name="incomingArmourBreak" number="400"/>"#),
        true,
        &["+1000 to Armour", "50% reduced Armour Break taken"],
    );
    close(unbroken.output().armour, 1000.0, "unbroken armour");
    close(broken.output().armour, 600.0, "armour after 400 break");
    close(
        display_value(broken.output(), "ArmourBreakTaken"),
        400.0,
        "removed 400",
    );
    close(
        mitigated.output().armour,
        800.0,
        "armour after 50% reduced break",
    );
    close(
        display_value(mitigated.output(), "ArmourBreakTaken"),
        200.0,
        "removed 200",
    );
    assert!(mitigated.output().physical_max_hit > broken.output().physical_max_hit);
}

// ---------------------------------------------------------------------------
// 4. Withered persistence & Abyssal Wasting infinite duration
// ---------------------------------------------------------------------------

#[test]
fn withered_infinite_and_ignite_preservation_default_to_cap_only_with_source() {
    // Game source: Cospri's Will (wither_never_expires) and Blackflame
    // (enemies_you_ignite_wither_does_not_expire).
    let xml = |config: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>{config}</Config>
</PathOfBuilding2>"#
        )
    };
    let source = "25% chance to inflict Withered for 2 seconds on Hit";

    // Without a Wither source, infinite duration does not invent stacks.
    let no_source = run_xml(
        &xml(""),
        true,
        &["Withered you inflict has infinite Duration"],
    );
    assert_eq!(
        display_value(no_source.output(), "WitheredStacksEffective"),
        0.0
    );
    assert_eq!(
        display_value(no_source.output(), "WitheredStacksPersist"),
        0.0
    );

    // With a player source + infinite duration and blank stacks -> defaults to 10-stack cap.
    let cospri_default = run_xml(
        &xml(""),
        true,
        &[source, "Withered you inflict has infinite Duration"],
    );
    assert_eq!(
        display_value(cospri_default.output(), "WitheredStacksEffective"),
        10.0
    );
    assert_eq!(
        display_value(cospri_default.output(), "WitheredStacksPersist"),
        1.0
    );

    // Explicit 0 overrides the 10-stack default.
    let cospri_zero = run_xml(
        &xml(r#"<Input name="multiplierWitheredStackCount" number="0"/>"#),
        true,
        &[source, "Withered you inflict has infinite Duration"],
    );
    assert_eq!(
        display_value(cospri_zero.output(), "WitheredStacksEffective"),
        0.0
    );

    // Explicit 4 takes precedence over the 10-stack default.
    let cospri_four = run_xml(
        &xml(r#"<Input name="multiplierWitheredStackCount" number="4"/>"#),
        true,
        &[source, "Withered you inflict has infinite Duration"],
    );
    assert_eq!(
        display_value(cospri_four.output(), "WitheredStacksEffective"),
        4.0
    );

    // Blackflame: generic EnemyIgnited is insufficient; EnemyIgnitedByYou activates persistence.
    let generic_ignite = run_xml(
        &xml(r#"<Input name="conditionEnemyIgnited" boolean="true"/>"#),
        true,
        &[source, "Withered does not expire on Enemies Ignited by you"],
    );
    assert_eq!(
        display_value(generic_ignite.output(), "WitheredStacksEffective"),
        0.0
    );
    assert_eq!(
        display_value(generic_ignite.output(), "WitheredStacksPersist"),
        0.0
    );

    let player_ignite = run_xml(
        &xml(r#"<Input name="conditionEnemyIgnitedByYou" boolean="true"/>"#),
        true,
        &[source, "Withered does not expire on Enemies Ignited by you"],
    );
    assert_eq!(
        display_value(player_ignite.output(), "WitheredStacksEffective"),
        10.0
    );
    assert_eq!(
        display_value(player_ignite.output(), "WitheredStacksPersist"),
        1.0
    );
}

#[test]
fn abyssal_wasting_infinite_duration_extends_regeneration_penalty() {
    // Game source: Grip of Kulemak, BuffDefinitions.abyssal_wasting (-50% Life regen, 6s),
    // abyssal_wasting_on_hit (`AbyssalWasted`), abyssal_wasting_infinite_duration.
    let xml = |age: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
  <Input name="enemyLifeRegeneration" number="200"/>
  {age}
</Config>
</PathOfBuilding2>"#
        )
    };
    let fresh = run_xml(
        &xml(r#"<Input name="timeSinceAbyssalWasting" number="2"/>"#),
        true,
        &["Inflict Abyssal Wasting on Hit"],
    );
    let expired = run_xml(
        &xml(r#"<Input name="timeSinceAbyssalWasting" number="8"/>"#),
        true,
        &["Inflict Abyssal Wasting on Hit"],
    );
    let infinite = run_xml(
        &xml(r#"<Input name="timeSinceAbyssalWasting" number="8"/>"#),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Abyssal Wasting you inflict has Infinite Duration",
        ],
    );
    let no_source = run_xml(
        &xml(r#"<Input name="timeSinceAbyssalWasting" number="2"/>"#),
        true,
        &["Abyssal Wasting you inflict has Infinite Duration"],
    );

    assert_eq!(display_value(fresh.output(), "AbyssalWastingActive"), 1.0);
    close(
        display_value(fresh.output(), "EnemyLifeRegeneration"),
        100.0,
        "50% reduced regen",
    );

    assert_eq!(display_value(expired.output(), "AbyssalWastingActive"), 0.0);
    close(
        display_value(expired.output(), "EnemyLifeRegeneration"),
        200.0,
        "expired -> full regen",
    );

    assert_eq!(
        display_value(infinite.output(), "AbyssalWastingActive"),
        1.0
    );
    assert_eq!(
        display_value(infinite.output(), "AbyssalWastingPersists"),
        1.0
    );
    close(
        display_value(infinite.output(), "EnemyLifeRegeneration"),
        100.0,
        "infinite persists past 6s",
    );

    assert_eq!(
        display_value(no_source.output(), "AbyssalWastingActive"),
        0.0
    );
    assert_eq!(
        display_value(no_source.output(), "AbyssalWastingPersists"),
        0.0
    );
}

// ---------------------------------------------------------------------------
// 5. Strikes Splash, Ignite Spread, and Curse Spread (nearbySecondaryEnemyCount)
// ---------------------------------------------------------------------------

#[test]
fn strikes_splash_scales_secondary_target_dps_for_strikes_only() {
    // Game source: Weapon Mastery: Ruin (32805) / Tribal Fury (750), melee_splash.
    let make_xml = |skill: &str, nearby: u32| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Shortsword
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="nearbySecondaryEnemyCount" number="{nearby}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let strike_base = run_xml(&make_xml("MeleePlayer", 3), true, &[]);
    let strike_splash = run_xml(
        &make_xml("MeleePlayer", 3),
        true,
        &["Strikes deal Splash Damage"],
    );
    let strike_zero = run_xml(
        &make_xml("MeleePlayer", 0),
        true,
        &["Strikes deal Splash Damage"],
    );
    let spell_splash = run_xml(
        &make_xml("FireballPlayer", 3),
        true,
        &["Strikes deal Splash Damage"],
    );

    // Primary DPS is unchanged by Splash.
    close(
        strike_splash.output().dps,
        strike_base.output().dps,
        "primary DPS unchanged",
    );
    assert_eq!(
        display_value(strike_splash.output(), "MeleeSplashTargets"),
        3.0
    );
    close(
        display_value(strike_splash.output(), "MeleeSplashSecondaryDPS"),
        strike_splash.output().average_damage * strike_splash.output().hit_speed * 3.0,
        "secondary DPS = 3x strike DPS",
    );
    assert_eq!(
        display_value(strike_zero.output(), "MeleeSplashSecondaryDPS"),
        0.0
    );
    assert_eq!(
        display_value(spell_splash.output(), "MeleeSplashTargets"),
        0.0
    );
    assert_eq!(
        display_value(spell_splash.output(), "MeleeSplashSecondaryDPS"),
        0.0
    );
}

#[test]
fn weapon_ignite_spread_delay_and_faster_ignite_spread() {
    // Game source: The Flame of Hope, local_ignite_proliferation_radius &
    // ignite_faster_burn_%_applies_to_ignite_proliferation_delay_ms.
    let xml = |stay: f64, nearby: u32, faster_spread: bool| {
        let faster_line = if faster_spread {
            "Modifiers which make Ignite deal damage faster also affect how quickly it Spreads\n"
        } else {
            ""
        };
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
The Flame of Hope
Shortsword
Implicits: 0
Adds 100 to 100 Fire Damage
Ignites inflicted with this Weapon Spread to other
Enemies that stay within 2 metres for 0.5 seconds
{faster_line}</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config>
  <Input name="nearbySecondaryEnemyCount" number="{nearby}"/>
  <Input name="nearbyIgniteStayTime" number="{stay}"/>
</Config>
</PathOfBuilding2>"#
        )
    };
    let extras = [
        "100% chance to Ignite on Hit",
        "Ignites you inflict deal Damage 25% faster",
    ];
    // Without faster-spread transfer: delay stays 0.5s, so stay=0.45s does not spread.
    let plain_short = run_xml(&xml(0.45, 2, false), true, &extras);
    close(
        display_value(plain_short.output(), "IgniteSpreadDelay"),
        0.5,
        "base 0.5s delay",
    );
    assert_eq!(
        display_value(plain_short.output(), "IgniteSpreadTargets"),
        0.0
    );

    // With faster-spread transfer: delay = 0.5 / 1.25 = 0.4s, so stay=0.45s spreads to 2 targets.
    let faster = run_xml(&xml(0.45, 2, true), true, &extras);
    close(
        display_value(faster.output(), "IgniteSpreadDelay"),
        0.4,
        "25% faster -> 0.4s delay",
    );
    assert_eq!(display_value(faster.output(), "IgniteSpreadTargets"), 2.0);
    assert!(display_value(faster.output(), "IgniteSpreadTotalDamage") > 0.0);
}

#[test]
fn curse_spread_on_death_transfers_player_hexes_only() {
    // Game source: Veilpiercer, transfer_hexes_to_X_nearby_enemies_on_kill.
    let xml = |died: bool, nearby: u32| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills>
  <Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="DespairPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="SnipersMarkPlayer" level="20" enabled="true"/></Skill>
</Skills>
<Config>
  <Input name="conditionCursedEnemyDied" boolean="{died}"/>
  <Input name="nearbySecondaryEnemyCount" number="{nearby}"/>
</Config>
</PathOfBuilding2>"#
        )
    };
    let line = "Curses you inflict spread to enemies within 3 metres when Cursed enemy dies";
    let off = run_xml(&xml(false, 4), true, &[line]);
    let on = run_xml(&xml(true, 4), true, &[line]);

    assert_eq!(display_value(off.output(), "CurseSpreadTargets"), 0.0);
    assert_eq!(display_value(off.output(), "CurseSpreadApplications"), 0.0);
    assert_eq!(display_value(on.output(), "CurseSpreadTargets"), 4.0);
    // Despair is a Hex; Sniper's Mark is a Mark and is excluded from Hex spread.
    assert_eq!(display_value(on.output(), "CurseSpreadApplications"), 4.0);
}

// ---------------------------------------------------------------------------
// 6. Crushing Blows (Crushing Impacts, passive 59372)
// ---------------------------------------------------------------------------

#[test]
fn crushing_blows_guarantee_heavy_stun_against_primed_enemies() {
    // Game source: Crushing Impacts (59372, crushing_blow); KeywordPopups.PrimedForStun
    // (Unique 70%, Rare 60%, Magic 50%, Normal 40%).
    let xml = |boss: &str, buildup: f64| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
  <Input name="enemyIsBoss" string="{boss}"/>
  <Input name="enemyHeavyStunBuildupBeforeHit" number="{buildup}"/>
</Config>
</PathOfBuilding2>"#
        )
    };
    let below_unique = run_xml(&xml("Boss", 65.0), true, &["Your Hits are Crushing Blows"]);
    let primed_unique = run_xml(&xml("Boss", 70.0), true, &["Your Hits are Crushing Blows"]);
    let primed_normal = run_xml(&xml("None", 40.0), true, &["Your Hits are Crushing Blows"]);

    assert_eq!(
        display_value(below_unique.output(), "CrushingBlowPrimedThreshold"),
        70.0
    );
    assert_eq!(
        display_value(below_unique.output(), "CrushingBlowHeavyStuns"),
        0.0
    );
    assert!(!below_unique.config().condition("AlwaysHeavyStunning"));

    assert_eq!(
        display_value(primed_unique.output(), "CrushingBlowPrimedThreshold"),
        70.0
    );
    assert_eq!(
        display_value(primed_unique.output(), "CrushingBlowHeavyStuns"),
        1.0
    );
    assert!(primed_unique.config().condition("AlwaysHeavyStunning"));

    assert_eq!(
        display_value(primed_normal.output(), "CrushingBlowPrimedThreshold"),
        40.0
    );
    assert_eq!(
        display_value(primed_normal.output(), "CrushingBlowHeavyStuns"),
        1.0
    );
}

// ---------------------------------------------------------------------------
// 7. Totems cannot die if Summoned Recently (passive 5660)
// ---------------------------------------------------------------------------

#[test]
fn recently_summoned_totems_cannot_die_respects_totem_and_recent_window() {
    // Game source: PassiveSkills 5660, totems_cannot_die_if_summoned_recently.
    let xml = |skill: &str, recent: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionSelectedTotemSummonedRecently" boolean="{recent}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let line = "Your Totems cannot die if they have been Summoned Recently";
    let base_totem = run_xml(&xml("ShockwaveTotemPlayer", true), true, &[]);
    let old_totem = run_xml(&xml("ShockwaveTotemPlayer", false), true, &[line]);
    let fresh_totem = run_xml(&xml("ShockwaveTotemPlayer", true), true, &[line]);
    let non_totem = run_xml(&xml("FireballPlayer", true), true, &[line]);

    assert_eq!(display_value(base_totem.output(), "TotemCannotDie"), 0.0);
    assert_eq!(display_value(old_totem.output(), "TotemCannotDie"), 0.0);
    assert_eq!(display_value(fresh_totem.output(), "TotemCannotDie"), 1.0);
    // Death prevention does not alter the totem's maximum Life.
    assert_eq!(
        fresh_totem.output().totem_life,
        base_totem.output().totem_life
    );
    assert_eq!(display_value(non_totem.output(), "TotemCannotDie"), 0.0);
}

// ---------------------------------------------------------------------------
// 8. Blood Loss leeched as Life on Killing Blow (Conviction, passive 13437)
// ---------------------------------------------------------------------------

#[test]
fn blood_loss_killing_blow_leech_creates_scaled_instance_and_respects_restrictions() {
    // Game source: Weapon Mastery: Conviction (13437), leech_%_blood_loss_of_target_on_kill.
    let xml = |skill: &str, blood_loss: f64| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="killingBlowEnemyBloodLoss" number="{blood_loss}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let line = "20% of Blood Loss on enemies Leeched as Life on Killing Blow";
    let base = run_xml(&xml("FireballPlayer", 1000.0), true, &[line]);
    let scaled = run_xml(
        &xml("FireballPlayer", 1000.0),
        true,
        &[line, "50% increased amount of Life Leeched"],
    );
    let proxy = run_xml(&xml("ShockwaveTotemPlayer", 1000.0), true, &[line]);

    close(
        display_value(base.output(), "BloodLossKillingBlowLifeLeech"),
        200.0,
        "20% of 1000",
    );
    assert!(display_value(base.output(), "BloodLossKillingBlowLifeLeechRate") > 0.0);
    close(
        display_value(scaled.output(), "BloodLossKillingBlowLifeLeech"),
        300.0,
        "20% * 1.5 of 1000",
    );
    assert_eq!(
        display_value(proxy.output(), "BloodLossKillingBlowLifeLeech"),
        0.0
    );
}

// ---------------------------------------------------------------------------
// 9. Full Armour Break Maim & Disable Enemy Regeneration (Punctured Lung 13482)
// ---------------------------------------------------------------------------

#[test]
fn punctured_lung_applies_maim_for_four_seconds_and_blocks_regen_while_broken() {
    // Game source: Punctured Lung (13482), maim_enemy_on_full_armour_break &
    // broken_armour_enemies_cannot_regenerate_life; Maim base duration = 4s.
    let xml = |age: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
  <Input name="conditionEnemyArmourBroken" boolean="true"/>
  <Input name="enemyLifeRegeneration" number="150"/>
  {age}
</Config>
</PathOfBuilding2>"#
        )
    };
    let mods = [
        "Enemies you Fully Armour Break are Maimed",
        "Enemies you Fully Armour Break cannot Regenerate Life",
    ];
    let other_actor = run_xml(&xml(""), true, &mods);
    let within_maim = run_xml(
        &xml(r#"<Input name="timeSinceEnemyArmourBreak" number="2"/>"#),
        true,
        &mods,
    );
    let past_maim = run_xml(
        &xml(r#"<Input name="timeSinceEnemyArmourBreak" number="5"/>"#),
        true,
        &mods,
    );

    // Blank age => broken by another actor => neither player-only effect applies.
    assert_eq!(
        display_value(other_actor.output(), "ArmourBreakMaimActive"),
        0.0
    );
    assert_eq!(
        display_value(other_actor.output(), "EnemyLifeRegenerationBlocked"),
        0.0
    );
    close(
        display_value(other_actor.output(), "EnemyLifeRegeneration"),
        150.0,
        "unblocked regen",
    );

    // 2s elapsed: both Maim (<4s) and regen block (<15s) apply.
    assert_eq!(
        display_value(within_maim.output(), "ArmourBreakMaimActive"),
        1.0
    );
    assert!(within_maim.config().condition("EnemyMaimed"));
    assert_eq!(
        display_value(within_maim.output(), "EnemyLifeRegenerationBlocked"),
        1.0
    );
    assert_eq!(
        display_value(within_maim.output(), "EnemyLifeRegeneration"),
        0.0
    );

    // 5s elapsed: Maim has expired (>=4s), regen block remains active (<15s).
    assert_eq!(
        display_value(past_maim.output(), "ArmourBreakMaimActive"),
        0.0
    );
    assert_eq!(
        display_value(past_maim.output(), "EnemyLifeRegenerationBlocked"),
        1.0
    );
    assert_eq!(
        display_value(past_maim.output(), "EnemyLifeRegeneration"),
        0.0
    );
}

// ---------------------------------------------------------------------------
// 10. Minions Revive faster (Lifelong Friend 31129 & generic MinionRevivalSpeed)
// ---------------------------------------------------------------------------

#[test]
fn companion_revive_time_applies_companion_only_bonus_only_without_other_minions() {
    // Game source: 1.0.0 patch notes (15s base Companion revive),
    // minion_resummon_speed_+% (`MinionRevivalSpeed`) and PassiveSkills 31129
    // (Lifelong Friend, minion_resummon_speed_+%_if_all_active_minions_are_companions).
    let companion_only = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills>
  <Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19" enabled="true"/></Skill>
</Skills>
</PathOfBuilding2>"#;
    let mixed_minions = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills>
  <Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="SummonSkeletalWarriorsPlayer" level="20" enabled="true" skillMinion="RaisedSkeletonWarriors" skillMinionSkill="1"/></Skill>
</Skills>
</PathOfBuilding2>"#;
    let base = run_xml(companion_only, true, &[]);
    let general = run_xml(companion_only, true, &["Minions Revive 20% faster"]);
    let both = run_xml(
        companion_only,
        true,
        &[
            "Minions Revive 20% faster",
            "Minions Revive 35% faster if all your Minions are Companions",
        ],
    );
    let mixed = run_xml(
        mixed_minions,
        true,
        &[
            "Minions Revive 20% faster",
            "Minions Revive 35% faster if all your Minions are Companions",
        ],
    );

    close(
        display_value(base.output(), "CompanionReviveTime"),
        15.0,
        "base 15s",
    );
    close(
        display_value(general.output(), "CompanionReviveTime"),
        15.0 / 1.20,
        "20% faster",
    );
    close(
        display_value(both.output(), "CompanionReviveTime"),
        15.0 / 1.55,
        "20% + 35% faster",
    );
    // Mixed minions keep generic 20% faster, excluding the Companion-only 35% bonus.
    close(
        display_value(mixed.output(), "CompanionReviveTime"),
        15.0 / 1.20,
        "mixed excludes companion-only",
    );
}

// ---------------------------------------------------------------------------
// 11. Companions use Life Flask at Low Life (Emergency Aid 33255)
// ---------------------------------------------------------------------------

#[test]
fn emergency_aid_uses_equipped_life_flask_on_companion_low_life_with_enough_charges() {
    // Game source: PassiveSkills 33255 (Emergency Aid, keystone_emergency_aid).
    let xml = |low_life: bool, charges: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills>
  <Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
  <Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19" enabled="true"/></Skill>
</Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Ultimate Life Flask
Implicits: 0
</Item><ItemSet id="1"><Slot name="Flask 1" itemId="1" active="false"/></ItemSet></Items>
<Config>
  <Input name="conditionCompanionReachedLowLife" boolean="{low_life}"/>
  {charges}
</Config>
</PathOfBuilding2>"#
        )
    };
    let line = "Your Companions use your Life Flasks when reaching Low Life";
    let off = run_xml(&xml(false, ""), true, &[line]);
    let full_charges = run_xml(&xml(true, ""), true, &[line]);
    let empty_charges = run_xml(
        &xml(
            true,
            r#"<Input name="companionLifeFlaskCharges" number="0"/>"#,
        ),
        true,
        &[line],
    );

    assert_eq!(
        display_value(off.output(), "Flask1CompanionLifeRecoveryOnLowLife"),
        0.0
    );
    let recovery = display_value(
        full_charges.output(),
        "Flask1CompanionLifeRecoveryOnLowLife",
    );
    let spent = display_value(
        full_charges.output(),
        "Flask1CompanionLifeFlaskChargesOnLowLife",
    );
    assert!(
        recovery > 0.0,
        "expected positive companion recovery, got {recovery}"
    );
    assert!(spent > 0.0, "expected flask charges spent, got {spent}");
    assert_eq!(
        display_value(
            empty_charges.output(),
            "Flask1CompanionLifeRecoveryOnLowLife"
        ),
        0.0
    );
    assert_eq!(
        display_value(
            empty_charges.output(),
            "Flask1CompanionLifeFlaskChargesOnLowLife"
        ),
        0.0
    );
}

// ---------------------------------------------------------------------------
// 12. Purifies on Killing Blow (Holy Longsword / Regalia Longsword)
// ---------------------------------------------------------------------------

#[test]
fn weapon_purify_on_killing_blow_is_weapon_local_and_computes_explosion_damage() {
    // Game source: Holy Longsword / Regalia Longsword implicit
    // local_weapon_purifies_corpse_on_killing_blow_chance_% = 100;
    // GameConstants.PurifiedCorpseExplodeLifePercent = 10.
    let xml = |off_hand_kill: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: NORMAL
Shortsword
Implicits: 0
</Item>
<Item id="2">Rarity: NORMAL
Shortsword
Implicits: 1
Purifies on Killing Blow
</Item>
<ItemSet id="1"><Slot name="Weapon 1" itemId="1"/><Slot name="Weapon 2" itemId="2"/></ItemSet>
</Items>
<Config>
  <Input name="conditionKillingBlowWithOffHand" boolean="{off_hand_kill}"/>
  <Input name="purifiedCorpseLife" number="5000"/>
</Config>
</PathOfBuilding2>"#
        )
    };
    let main_hand = run_xml(&xml(false), true, &[]);
    let off_hand = run_xml(&xml(true), true, &[]);

    assert_eq!(
        display_value(main_hand.output(), "PurifyOnKillingBlowChance"),
        0.0
    );
    assert_eq!(
        display_value(main_hand.output(), "PurifyExplosionBaseDamage"),
        0.0
    );
    assert_eq!(
        display_value(off_hand.output(), "PurifyOnKillingBlowChance"),
        100.0
    );
    close(
        display_value(off_hand.output(), "PurifyExplosionBaseDamage"),
        500.0,
        "10% of 5000",
    );
}

// ---------------------------------------------------------------------------
// 13. Offerings Maximum Life (BoneOffering / PainOffering / SoulOffering)
// ---------------------------------------------------------------------------

#[test]
fn offering_maximum_life_uses_spike_variety_and_scales_with_offering_and_minion_life() {
    // Game source: RePoE MonsterVarieties (BoneOfferingSpike 35%, PainOfferingSpike /
    // PowerOfferingSpike 18% of AllyLife), offering_life_+%, PassiveSkills Stigmata.
    let xml = |skill: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#
        )
    };
    let bone_base = run_xml(&xml("BoneOfferingPlayer"), true, &[]);
    let pain_base = run_xml(&xml("PainOfferingPlayer"), true, &[]);
    let bone_scaled = run_xml(
        &xml("BoneOfferingPlayer"),
        true,
        &[
            "Offerings have 22% increased Maximum Life",
            "Offerings have 30% reduced Maximum Life",
            "Minions have 20% increased maximum Life",
        ],
    );

    let level = pobr_calc::calc::minion_level_from_gem_level(20);
    let ally_life = f64::from(data().constants.monster_scaling.ally_life_at(level));
    let expected_bone = (ally_life * 0.35).floor();
    let expected_pain = (ally_life * 0.18).floor();

    close(
        display_value(bone_base.output(), "OfferingLife"),
        expected_bone,
        "BoneOffering 35%",
    );
    close(
        display_value(pain_base.output(), "OfferingLife"),
        expected_pain,
        "PainOffering 18%",
    );
    // Net inc = +22% - 30% + 20% = +12%
    close(
        display_value(bone_scaled.output(), "OfferingLife"),
        (expected_bone * 1.12).round(),
        "OfferingLife + Minion Life inc",
    );
    assert!(!bone_scaled.detail_sources("OfferingLife").is_empty());
}
