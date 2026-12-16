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

#[test]
fn abyssal_wasting_riders_apply_only_when_active() {
    // Game source: Grip of Kulemak (PassageUnique*AbyssalWasting*),
    // BuffDefinitions.abyssal_wasting, BuffDefinitions.debilitate.
    let xml = |extra_config: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Evasion Coat
Simple Robe
Implicits: 0
+1000 to Evasion Rating
+200 to maximum Life
</Item><ItemSet id="1"><Slot name="Body Armour" itemId="1"/></ItemSet></Items>
<Config>{extra_config}</Config>
</PathOfBuilding2>"#
        )
    };
    let active_cfg = r#"<Input name="timeSinceAbyssalWasting" number="2"/>"#;
    let expired_cfg = r#"<Input name="timeSinceAbyssalWasting" number="8"/>"#;

    // 1. Fire resistance reduction scaled by AbyssalWastingEffect raises Fireball DPS.
    let base = run_xml(&xml(active_cfg), true, &["Inflict Abyssal Wasting on Hit"]);
    let res_only = run_xml(
        &xml(active_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Abyssal Wasting also applies -15% to Fire Resistance",
        ],
    );
    let res_scaled = run_xml(
        &xml(active_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Abyssal Wasting also applies -15% to Fire Resistance",
            "100% increased Magnitude of Abyssal Wasting you inflict",
        ],
    );
    let res_expired = run_xml(
        &xml(expired_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Abyssal Wasting also applies -15% to Fire Resistance",
        ],
    );
    assert!(
        res_only.output().dps > base.output().dps,
        "Abyssal Wasting -15% Fire Res should raise Fireball DPS: {} vs {}",
        res_only.output().dps,
        base.output().dps
    );
    assert!(
        res_scaled.output().dps > res_only.output().dps,
        "100% increased Abyssal Wasting Effect should double the Fire Res penalty: {} vs {}",
        res_scaled.output().dps,
        res_only.output().dps
    );
    close(
        res_expired.output().dps,
        base.output().dps,
        "expired Abyssal Wasting must not lower enemy Fire Resistance",
    );

    // 2. Prevents Crits, Debilitate (-10% enemy damage), and Blind all raise EHP.
    let crit_cfg = r#"<Input name="timeSinceAbyssalWasting" number="2"/><Input name="enemyCritChance" number="50"/>"#;
    let base_def = run_xml(&xml(crit_cfg), true, &["Inflict Abyssal Wasting on Hit"]);
    let no_crit = run_xml(
        &xml(crit_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Abyssal Wasting you inflict also prevents targets from dealing Critical Hits",
        ],
    );
    let debilitated = run_xml(
        &xml(crit_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Targets affected by Abyssal Wasting you inflict are Debilitated",
        ],
    );
    let blinded = run_xml(
        &xml(crit_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Targets affected by Abyssal Wasting you inflict are Blinded",
        ],
    );
    assert!(
        no_crit.output().total_ehp > base_def.output().total_ehp,
        "Abyssal Wasting NeverCrit should raise EHP: {} vs {}",
        no_crit.output().total_ehp,
        base_def.output().total_ehp
    );
    assert!(
        debilitated.output().physical_max_hit > base_def.output().physical_max_hit,
        "Abyssal Wasting Debilitated (-10% enemy damage) should raise max hit: {} vs {}",
        debilitated.output().physical_max_hit,
        base_def.output().physical_max_hit
    );
    assert!(
        blinded.output().evade_chance > base_def.output().evade_chance,
        "Abyssal Wasting Blinded should raise evade chance: {} vs {}",
        blinded.output().evade_chance,
        base_def.output().evade_chance
    );

    // 3. Player-side riders gated on EnemyAbyssalWasted: Explode, Onslaught, Withered, Rage.
    let riders_cfg = r#"<Input name="timeSinceAbyssalWasting" number="2"/><Input name="conditionKilledRecently" boolean="true"/><Input name="multiplierWitheredStackCount" number="5"/><Input name="multiplierRage" number="20"/>"#;
    let base_riders = run_xml(&xml(riders_cfg), true, &["Inflict Abyssal Wasting on Hit"]);
    let with_riders = run_xml(
        &xml(riders_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Abyssal Wasting you inflict also gives targets 10% chance to explode on death, dealing a tenth of their life as Physical Damage",
            "10% chance to gain Onslaught for 3 seconds when you kill an enemy affected by Abyssal Wasting",
            "10% chance to inflict Withered with Hits against targets affected by Abyssal Wasting",
            "40% increased chance to inflict Ailments against Enemies affected by Abyssal Wasting",
            "30% increased Immobilisation buildup against targets affected by Abyssal Wasting",
            "Gain 1 Rage when you kill an enemy affected by Abyssal Wasting",
        ],
    );
    close(
        display_value(with_riders.output(), "ExplodeChance"),
        10.0,
        "Abyssal Wasting explode chance",
    );
    let with_scaled_explode = run_xml(
        &xml(riders_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Abyssal Wasting you inflict also gives targets 10% chance to explode on death, dealing a tenth of their life as Physical Damage",
            "100% increased Magnitude of Abyssal Wasting you inflict",
        ],
    );
    close(
        display_value(with_scaled_explode.output(), "ExplodeChance"),
        20.0,
        "100% increased Abyssal Wasting Magnitude should double explode chance",
    );
    let with_expired_explode = run_xml(
        &xml(expired_cfg),
        true,
        &[
            "Inflict Abyssal Wasting on Hit",
            "Abyssal Wasting you inflict also gives targets 10% chance to explode on death, dealing a tenth of their life as Physical Damage",
        ],
    );
    close(
        display_value(with_expired_explode.output(), "ExplodeChance"),
        0.0,
        "expired Abyssal Wasting must not grant explode chance",
    );
    let mut ignite_trace = pobr_calc::TraceGraph::new();
    let (_, ignite_node) = pobr_calc::calc::ailment::ignite_traced(
        &pobr_calc::calc::ailment::AilmentSource::new(1000.0, 1.0, 0.0, false),
        &res_only.env().player.mod_db,
        &res_only.env().enemy.mod_db,
        &res_only.env().cfg,
        1000.0,
        &mut ignite_trace,
    );
    assert!(
        ignite_trace
            .source_ancestors(ignite_node)
            .iter()
            .any(|src| src.id == "abyssal_wasting.fire_res"),
        "Abyssal Wasting FireResist reduction should feed into Ignite AilmentEffMult trace"
    );
    assert!(
        with_riders.output().hit_speed > base_riders.output().hit_speed,
        "Onslaught on kill while Abyssal Wasting is active should raise cast speed: {} vs {}",
        with_riders.output().hit_speed,
        base_riders.output().hit_speed
    );
    assert_eq!(
        display_value(with_riders.output(), "WitheredStacksEffective"),
        5.0
    );
    assert!(
        display_value(with_riders.output(), "IgniteChancePerHit")
            > display_value(base_riders.output(), "IgniteChancePerHit"),
        "Abyssal Wasting AilmentChance should raise ignite chance: {} vs {}",
        display_value(with_riders.output(), "IgniteChancePerHit"),
        display_value(base_riders.output(), "IgniteChancePerHit")
    );
    assert!(
        display_value(with_riders.output(), "HeavyStunBuildupAvg")
            > display_value(base_riders.output(), "HeavyStunBuildupAvg"),
        "Abyssal Wasting Immobilisation buildup should raise Heavy Stun buildup: {} vs {}",
        display_value(with_riders.output(), "HeavyStunBuildupAvg"),
        display_value(base_riders.output(), "HeavyStunBuildupAvg")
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

// ---------------------------------------------------------------------------
// 14. Batch 23-C mechanics: Druidic Prowess, Infusions, Darkness, Neurotoxin,
//     Lasting Anguish, Hunting Companion, Bone Offering, Utmost Offering,
//     Minion Revive Time, Inherent Rage Loss, Ally Charges, Arcane Surge
// ---------------------------------------------------------------------------

#[test]
fn druidic_prowess_scales_skill_speed_and_rage_on_spell_hit_capped_at_3() {
    let run = |stacks: Option<u32>, with_source: bool| {
        let cfg = stacks.map_or_else(String::new, |n| {
            format!(r#"<Config><Input name="multiplierDruidicProwess" number="{n}"/></Config>"#)
        });
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
{cfg}</PathOfBuilding2>"#
        );
        let extra: Vec<&str> = if with_source {
            vec!["Gain 1 Druidic Prowess for every 20 total Rage spent"]
        } else {
            vec![]
        };
        run_xml(&xml, true, &extra)
    };

    let base = run(None, true);
    let one = run(Some(1), true);
    let three = run(Some(3), true);
    let five = run(Some(5), true);
    let no_source = run(Some(3), false);

    close(
        display_value(base.output(), "RageOnSpellHit"),
        0.0,
        "0 stacks",
    );
    close(
        display_value(one.output(), "RageOnSpellHit"),
        3.0,
        "1 stack",
    );
    close(
        display_value(three.output(), "RageOnSpellHit"),
        9.0,
        "3 stacks",
    );
    close(
        display_value(five.output(), "RageOnSpellHit"),
        9.0,
        "capped at 3",
    );
    close(
        display_value(no_source.output(), "RageOnSpellHit"),
        0.0,
        "requires source",
    );
    assert!(display_value(one.output(), "HitSpeed") > display_value(base.output(), "HitSpeed"));
    assert!(display_value(three.output(), "HitSpeed") > display_value(one.output(), "HitSpeed"));
    close(
        display_value(three.output(), "HitSpeed"),
        display_value(five.output(), "HitSpeed"),
        "speed capped at 3",
    );
}

#[test]
fn elemental_infusion_duration_preservation_and_power_charge_generation() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="infusionsConsumedPerSecond" number="2.5"/></Config>
</PathOfBuilding2>"#;
    let base = run_xml(xml, true, &[]);
    let modded = run_xml(
        xml,
        true,
        &[
            "30% increased Elemental Infusion duration",
            "10% reduced Elemental Infusion duration",
            "Skills have 15% chance to not remove Elemental Infusions but still count as consuming them",
            "Gain a Power Charge when you consume an Elemental Infusion",
        ],
    );
    close(
        display_value(base.output(), "ElementalInfusionDuration"),
        20.0,
        "base infusion duration",
    );
    close(
        display_value(modded.output(), "ElementalInfusionDuration"),
        24.0,
        "20 * 1.20",
    );
    close(
        display_value(modded.output(), "InfusionPreservationChance"),
        15.0,
        "preservation chance",
    );
    close(
        display_value(modded.output(), "PowerChargeOnInfusionConsumption"),
        1.0,
        "1 power charge per consumption",
    );
    close(
        display_value(modded.output(), "PowerChargesGeneratedPerSecond"),
        2.5,
        "2.5 infusions/s * 1",
    );
    assert!(modded.derived_detail("ElementalInfusionDuration").is_some());
}

#[test]
fn maximum_darkness_handles_shadow_default_and_chayula_override() {
    let xml = r#"<PathOfBuilding2>
<Build level="80" className="Shadow" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#;
    let none = run_xml(xml, true, &[]);
    let shadow = run_xml(xml, true, &["+5 to Maximum Darkness"]);
    let chayula = run_xml(
        xml,
        true,
        &["Base Maximum Darkness is 100", "+5 to Maximum Darkness"],
    );
    close(
        display_value(none.output(), "MaximumDarkness"),
        0.0,
        "no source",
    );
    close(
        display_value(shadow.output(), "MaximumDarkness"),
        35.0,
        "30 + 5",
    );
    close(
        display_value(chayula.output(), "MaximumDarkness"),
        105.0,
        "100 + 5",
    );
}

#[test]
fn neurotoxin_buildup_and_paralysis_chaos_damage_taken() {
    let run = |paralysed: bool, boss: &str, flat_phys: u32, with_source: bool| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true">
<Gem skillId="MeleeDaggerPlayer" level="20" enabled="true"/>
<Gem skillId="SupportImpalePlayer" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Glass Shank
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config>
<Input name="enemyIsBoss" string="{boss}"/>
<Input name="conditionEnemyParalysedByNeurotoxin" boolean="{paralysed}"/>
</Config>
</PathOfBuilding2>"#
        );
        let added = format!("Adds {flat_phys} to {flat_phys} Physical Damage to Attacks");
        let mut extra = vec![
            added.as_str(),
            "50% increased Attack Damage against Immobilised Enemies",
            "• Impales inflicted are Spectral",
        ];
        if with_source {
            extra.push("• Chaos area damage dealt when Extracting Impales inflicts Neurotoxin");
        }
        run_xml(&xml, true, &extra)
    };
    // Mid-range hit vs Unique (Pinnacle) enemy: strictly between 1% floor and 20% Unique cap.
    let off = run(false, "Pinnacle", 10_000, true);
    let on = run(true, "Pinnacle", 10_000, true);
    let no_source = run(true, "Pinnacle", 10_000, false);
    let explosion = display_value(off.output(), "SpectralImpaleExplosionDamagePerStack");
    let buildup = display_value(off.output(), "NeurotoxinBuildupPerSpectralImpale");
    let threshold = display_value(off.output(), "EnemyAilmentThreshold");
    assert!(explosion > 0.0 && threshold > 0.0);
    let expected = (explosion / threshold) * 80.0;
    assert!(
        expected > 1.0 && expected < 20.0,
        "test fixture should land in mid-range (1%..20%), got {expected}"
    );
    close(buildup, expected, "GameConstants.NeurotoxinMultiplier = 80");

    // Below MinNeurotoxinPercentAppliedPerHit (1%) -> 0%.
    let tiny = run(false, "Pinnacle", 1, true);
    close(
        display_value(tiny.output(), "NeurotoxinBuildupPerSpectralImpale"),
        0.0,
        "below 1% minimum floor",
    );

    // High damage: capped at MaxNeurotoxinPercentAppliedPerHitVsUnique (20%) for Unique,
    // uncapped above 20% (up to 100%) for non-Unique.
    let huge_unique = run(false, "Pinnacle", 500_000, true);
    let huge_normal = run(false, "None", 500_000, true);
    close(
        display_value(huge_unique.output(), "NeurotoxinBuildupPerSpectralImpale"),
        20.0,
        "capped at 20% vs Unique",
    );
    close(
        display_value(huge_normal.output(), "NeurotoxinBuildupPerSpectralImpale"),
        100.0,
        "capped at 100% vs non-Unique",
    );

    // Paralysed by Neurotoxin sets EnemyImmobilised (boosting the physical-only Attack
    // Damage against Immobilised Enemies mod) and stays inactive without the source or toggle.
    assert!(!off.config().condition("EnemyImmobilised"));
    assert!(!no_source.config().condition("EnemyImmobilised"));
    assert!(on.config().condition("EnemyImmobilised"));
    assert!(
        on.output().dps > off.output().dps,
        "Neurotoxin paralysis should activate EnemyImmobilised: on={} off={}",
        on.output().dps,
        off.output().dps
    );
    close(
        no_source.output().dps,
        off.output().dps,
        "checkbox without Neurotoxin source must not activate Paralysis or EnemyImmobilised",
    );

    // Chaos damage taken also increases (+20% via GameConstants.BaseParalysisIncreasedChaosDamageTaken).
    let chaos_run = |paralysed: bool| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true">
<Gem skillId="MeleeDaggerPlayer" level="20" enabled="true"/>
<Gem skillId="SupportImpalePlayer" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Glass Shank
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="conditionEnemyParalysedByNeurotoxin" boolean="{paralysed}"/></Config>
</PathOfBuilding2>"#
        );
        run_xml(
            &xml,
            true,
            &[
                "Adds 200 to 200 Chaos Damage to Attacks",
                "• Impales inflicted are Spectral",
                "• Chaos area damage dealt when Extracting Impales inflicts Neurotoxin",
            ],
        )
    };
    let chaos_off = chaos_run(false);
    let chaos_on = chaos_run(true);
    assert!(
        chaos_on.output().dps > chaos_off.output().dps,
        "Neurotoxin paralysis should increase Chaos hit damage taken: on={} off={}",
        chaos_on.output().dps,
        chaos_off.output().dps
    );
}

#[test]
fn lasting_anguish_reduces_enemy_life_regeneration_per_extracted_impale() {
    let run = |extracted: u32| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>
<Input name="enemyLifeRegeneration" number="100"/>
<Input name="multiplierImpalesExtractedFromEnemyPast8Seconds" number="{extracted}"/>
</Config>
</PathOfBuilding2>"#
        );
        run_xml(
            &xml,
            true,
            &[
                "20% reduced Life Regeneration Rate of targets per Impale you have Extracted from them in the past 8 seconds",
            ],
        )
    };
    close(
        display_value(run(0).output(), "EnemyLifeRegeneration"),
        100.0,
        "0 extractions",
    );
    close(
        display_value(run(3).output(), "EnemyLifeRegeneration"),
        40.0,
        "3 * 20% reduced -> 40",
    );
    close(
        display_value(run(6).output(), "EnemyLifeRegeneration"),
        0.0,
        "clamped at 0",
    );
}

#[test]
fn hunting_companion_grants_culling_strike_against_beasts_only() {
    let run = |beast: bool, with_companion: bool| {
        let companion = if with_companion {
            r#"<Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19" enabled="true"/></Skill>"#
        } else {
            ""
        };
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>{companion}</Skills>
<Config><Input name="conditionEnemyBeast" boolean="{beast}"/></Config>
</PathOfBuilding2>"#
        );
        run_xml(
            &xml,
            true,
            &["Culling Strike against Beasts while your Companion is in your Presence"],
        )
    };
    let no_beast = run(false, true);
    let no_comp = run(true, false);
    let both = run(true, true);
    close(
        display_value(no_beast.output(), "CullMultiplier"),
        1.0,
        "not beast",
    );
    close(
        display_value(no_comp.output(), "CullMultiplier"),
        1.0,
        "no companion",
    );
    assert!(
        display_value(both.output(), "CullMultiplier") > 1.0,
        "Beast + Companion should enable Culling Strike"
    );
}

#[test]
fn bone_offering_reduces_minion_hit_damage_taken_and_utmost_offering_protects_recent_offerings() {
    let xml = |recent: bool| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills>
<Skill enabled="true"><Gem skillId="BoneOfferingPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="SummonSkeletalWarriorsPlayer" level="20" enabled="true"/></Skill>
</Skills>
<Config><Input name="conditionSelectedOfferingCreatedRecently" boolean="{recent}"/></Config>
</PathOfBuilding2>"#
        )
    };
    let base = run_xml(&xml(false), true, &[]);
    let boosted = run_xml(
        &xml(true),
        true,
        &[
            "Offering Skills have 30% increased Buff effect",
            "Offerings cannot be damaged if they have been created Recently",
            "Minions Revive 50% faster",
        ],
    );
    // Bone Offering lv20 grants less Damage taken from Hits to minions; +30% Buff effect scales it further.
    let base_taken_more = base.minion_stat_totals(0, "DamageTakenWhenHit").2;
    let boosted_taken_more = boosted.minion_stat_totals(0, "DamageTakenWhenHit").2;
    assert!(
        base_taken_more < 1.0,
        "expected Bone Offering DamageTakenWhenHit MORE < 1, got {base_taken_more}"
    );
    assert!(
        boosted_taken_more < base_taken_more,
        "expected Offering Buff effect to strengthen Bone Offering: {boosted_taken_more} vs {base_taken_more}"
    );
    close(
        display_value(base.output(), "OfferingCannotBeDamaged"),
        0.0,
        "not recent",
    );
    close(
        display_value(boosted.output(), "OfferingCannotBeDamaged"),
        1.0,
        "recent offering cannot be damaged",
    );
    close(
        display_value(base.output(), "MinionRevivalSpeedModifier"),
        0.0,
        "baseline 0% revival speed modifier",
    );
    close(
        display_value(boosted.output(), "MinionRevivalSpeedModifier"),
        50.0,
        "+50% minion revival speed modifier",
    );

    // Persistent reservation buffs that spawn temporary non-reviving minions (no
    // `is_resummoning_minion` implicit stat, e.g. Raging Spirits) must not report
    // MinionRevivalSpeedModifier.
    let srs_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills>
<Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="RagingSpiritsPlayer" level="20" enabled="true"/></Skill>
</Skills>
</PathOfBuilding2>"#;
    let srs = run_xml(srs_xml, true, &["Minions Revive 50% faster"]);
    close(
        display_value(srs.output(), "MinionRevivalSpeedModifier"),
        0.0,
        "Raging Spirits is not a reviving minion",
    );
}

#[test]
fn inherent_rage_loss_ally_charges_and_arcane_surge_on_minion_death() {
    let run = |minions_died: bool, extra: &[&str]| {
        let xml = format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionMinionsDiedRecently" boolean="{minions_died}"/></Config>
</PathOfBuilding2>"#
        );
        run_xml(&xml, true, extra)
    };
    let slower = run(
        false,
        &[
            "Inherent loss of Rage is 20% slower",
            "Inherent Rage loss starts 2 seconds later",
            "10% chance to grant a Endurance Charge to Allies in your Presence on Hit",
            "15% chance to grant a Frenzy Charge to Allies in your Presence on Hit",
            "25% chance to grant a Power Charge to Allies in your Presence on Hit",
            "Gain Arcane Surge when a Minion Dies",
        ],
    );
    let prevented = run(
        true,
        &[
            "Inherent loss of Rage is 20% slower",
            "No inherent loss of Rage",
            "Gain Arcane Surge when a Minion Dies",
        ],
    );
    close(
        display_value(slower.output(), "InherentRageLossRate"),
        4.0,
        "5 * (1 - 0.20) = 4.0",
    );
    close(
        display_value(slower.output(), "InherentRageLossDelay"),
        6.0,
        "4 + 2 = 6.0",
    );
    close(
        display_value(prevented.output(), "InherentRageLossRate"),
        0.0,
        "prevented",
    );
    close(
        display_value(slower.output(), "AllyEnduranceChargeOnHitChance"),
        10.0,
        "endurance",
    );
    close(
        display_value(slower.output(), "AllyFrenzyChargeOnHitChance"),
        15.0,
        "frenzy",
    );
    close(
        display_value(slower.output(), "AllyPowerChargeOnHitChance"),
        25.0,
        "power",
    );
    // Arcane Surge grants cast speed & mana regen when Condition:MinionsDiedRecently is true.
    assert!(
        display_value(prevented.output(), "HitSpeed") > display_value(slower.output(), "HitSpeed"),
        "Arcane Surge on Minion Death should raise cast speed when MinionsDiedRecently is on"
    );
}

// ---------------------------------------------------------------------------
// 15. mods23-B: Nightguard, Eldritch Empowerment, Staunch Deflection,
//     From the Ashes, Always Ignite on Full Life, Leech vs Ignited,
//     Fully Armour Broken -> Full Life, Charm Slow Potency, Fists of Stone
// ---------------------------------------------------------------------------

#[test]
fn embrace_the_night_nightguard_absorbs_hit_pool_only_when_available_is_configured() {
    let xml = |config: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="12799"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>{config}</Config>
</PathOfBuilding2>"#
        )
    };
    let line = "If you would lose Energy Shield or Life from taking Damage, Reserve that much Nightguard instead if able";
    // Without availableNightguard, Embrace the Night does not invent a pool.
    let base = run_xml(&xml(""), true, &["Base Maximum Nightguard is 500"]);
    let unset = run_xml(&xml(""), true, &["Base Maximum Nightguard is 500", line]);
    close(
        unset.output().physical_max_hit,
        base.output().physical_max_hit,
        "unset availableNightguard adds 0",
    );

    // With availableNightguard=300 (<= 500 max), max hit rises by 300.
    let partial = run_xml(
        &xml(r#"<Input name="availableNightguard" number="300"/>"#),
        true,
        &["Base Maximum Nightguard is 500", line],
    );
    close(
        partial.output().physical_max_hit - base.output().physical_max_hit,
        300.0,
        "300 available Nightguard extends physical max hit",
    );

    // Over-cap availableNightguard=900 clamps to MaximumNightguard=500.
    let clamped = run_xml(
        &xml(r#"<Input name="availableNightguard" number="900"/>"#),
        true,
        &["Base Maximum Nightguard is 500", line],
    );
    close(
        clamped.output().physical_max_hit - base.output().physical_max_hit,
        500.0,
        "clamped to MaximumNightguard",
    );
}

#[test]
fn eldritch_staunch_from_the_ashes_charm_slow_and_full_break_full_life_work_end_to_end() {
    let xml = |config: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config>{config}</Config>
</PathOfBuilding2>"#
        )
    };

    // Eldritch Empowerment + Staunch Deflection + From the Ashes + Charm Slow Potency
    let res = run_xml(
        &xml(r#"<Input name="conditionUsedCharmRecently" boolean="true"/>
<Input name="nearbySecondaryEnemyCount" number="2"/>
<Input name="nearbyIgniteStayTime" number="1"/>"#),
        true,
        &[
            "+1000 to maximum Energy Shield",
            "50% reduced Action Speed",
            "Sacrifice 3% of maximum Energy Shield when you Cast a Spell",
            "Sacrificing Energy Shield does not interrupt Recharge",
            "Deflected Hits cannot inflict Bleeding on you",
            "Deflected Hits cannot inflict Maim on you",
            "20% reduced Slowing Potency of Debuffs on You if you've used a Charm Recently",
            "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 1 second",
        ],
    );
    let out = res.output();
    close(
        display_value(out, "SpellCastEnergyShieldSacrifice"),
        (out.energy_shield * 0.03).floor(),
        "3% ES sacrifice on spell cast",
    );
    assert_eq!(
        display_value(out, "EnergyShieldSacrificeDoesNotInterruptRecharge"),
        1.0
    );
    assert_eq!(display_value(out, "DeflectedHitBleedingImmunity"), 1.0);
    assert_eq!(display_value(out, "DeflectedHitMaimImmunity"), 1.0);
    close(
        display_value(out, "IgniteSpreadDelay"),
        1.0,
        "From the Ashes global Ignite spread delay",
    );
    assert_eq!(display_value(out, "IgniteSpreadTargets"), 2.0);
    assert!(
        display_value(out, "IgniteSpreadTotalDamage") > 0.0,
        "From the Ashes global Ignite spread active on Spell"
    );

    // Multiple coexisting global Ignite spread sources take the shortest positive delay
    // (0.5 s vs 1.0 s -> 0.5 s, and 0.5 s + 0.5 s -> 0.5 s, never summed).
    for spread_lines in [
        vec![
            "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 0.5 seconds",
            "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 1 second",
        ],
        vec![
            "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 0.5 seconds",
            "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 0.5 seconds",
        ],
    ] {
        let multi = run_xml(
            &xml(r#"<Input name="nearbySecondaryEnemyCount" number="2"/>
<Input name="nearbyIgniteStayTime" number="0.6"/>"#),
            true,
            &spread_lines,
        );
        close(
            display_value(multi.output(), "IgniteSpreadDelay"),
            0.5,
            "multiple IgniteSpreadDelay sources take minimum positive delay",
        );
        assert_eq!(display_value(multi.output(), "IgniteSpreadTargets"), 2.0);
    }

    // Without conditionUsedCharmRecently, 50% slow stays full (0.50 action speed vs 0.60).
    let no_charm = run_xml(
        &xml(""),
        true,
        &[
            "50% reduced Action Speed",
            "20% reduced Slowing Potency of Debuffs on You if you've used a Charm Recently",
        ],
    );
    assert!(
        out.action_rate > no_charm.output().action_rate,
        "20% reduced slow potency should raise slowed action rate: {} vs {}",
        out.action_rate,
        no_charm.output().action_rate
    );

    // Targets you Fully Armour Break count as on Full Life activates EnemyFullLife.
    let break_full_life = run_xml(
        &xml(r#"<Input name="conditionEnemyArmourBroken" boolean="true"/>"#),
        true,
        &[
            "Targets you Fully Armour Break count as on Full Life",
            "50% increased Damage with Hits against Enemies that are on Full Life",
        ],
    );
    let break_plain = run_xml(
        &xml(r#"<Input name="conditionEnemyArmourBroken" boolean="true"/>"#),
        true,
        &["50% increased Damage with Hits against Enemies that are on Full Life"],
    );
    assert!(break_full_life.config().condition("EnemyFullLife"));
    assert!(break_full_life.output().average_damage > break_plain.output().average_damage);
}

#[test]
fn weapon_always_ignite_on_full_life_and_leech_vs_ignited_and_fists_of_stone_apply() {
    // 1. Weapon always Ignite on Full Life + Leech Physical Attack vs Ignited + Fists of Stone.
    let xml = |config: &str| {
        format!(
            r#"<PathOfBuilding2>
<Build level="97" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="IceShotPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
Test Bow
Heavy Bow
Implicits: 0
Adds 100 to 100 Physical Damage
Adds 10 to 10 Fire Damage
Hits with this Weapon always Ignite targets that are on Full Life
</Item>
<Item id="2">Rarity: UNIQUE
Lochtonial Caress
Fists of Stone
Implicits: 2
Has +3 to Evasion Rating per 2 player levels
Has +1 to maximum Energy Shield per 2 player levels
Has +1 to Evasion Rating per 2 player levels
Has +1 to maximum Energy Shield per 2 player levels
</Item>
<ItemSet id="1">
  <Slot name="Weapon 1" itemId="1"/>
  <Slot name="Gloves" itemId="2"/>
</ItemSet>
</Items>
<Config>{config}</Config>
</PathOfBuilding2>"#
        )
    };
    let off = run_xml(
        &xml(""),
        true,
        &["Leech 10% of Physical Attack Damage as Life against Ignited Enemies"],
    );
    let on = run_xml(
        &xml(r#"<Input name="conditionEnemyFullLife" boolean="true"/>
<Input name="conditionEnemyIgnited" boolean="true"/>"#),
        true,
        &["Leech 10% of Physical Attack Damage as Life against Ignited Enemies"],
    );
    assert!(display_value(off.output(), "IgniteChancePerHit") < 100.0);
    close(
        display_value(on.output(), "IgniteChancePerHit"),
        100.0,
        "AlwaysIgnite on Full Life",
    );
    assert_eq!(off.output().life_leech_gain_rate, 0.0);
    assert!(on.output().life_leech_gain_rate > 0.0);
    // Fists of Stone at level 97: floor(97/2) = 48 -> +192 Evasion, +96 ES local.
    assert!(
        on.output().evasion >= 192.0,
        "evasion {}",
        on.output().evasion
    );
    assert!(
        on.output().energy_shield >= 96.0,
        "es {}",
        on.output().energy_shield
    );
}
