use pobr_build::{Build, DataOrchestratorOptions, calculate_with_data_session, parse_build};
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use pobr_rules::session::CompletedCalculationSession;

fn fixture(skill: &str, nodes: &str, ordinal: u32) -> Build {
    let weapon = if skill.contains("Trap") {
        "Basket Trap"
    } else {
        "Felled Greatclub"
    };
    parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Duelist" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="{ordinal}" enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
</PathOfBuilding2>"#)).unwrap()
}

fn run(build: &Build, lines: &[&str]) -> CompletedCalculationSession {
    calculate_with_data_session(
        build,
        crate::test_data(),
        &DataOrchestratorOptions {
            extra_modifier_texts: lines.iter().map(|line| line.to_string()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn warcry_and_presence_recovery_use_final_pools_without_leaking_into_regeneration() {
    let lines = [
        "50% increased maximum Life",
        "20% increased maximum Mana",
        "Recover 3% of your maximum Life when an Enemy dies in your Presence",
    ];
    let warcry = fixture("SeismicCryPlayer", "1169", 1);
    let session = run(&warcry, &lines);
    let out = session.output();
    assert_eq!(
        out.action_effects.warcry_life_recovery,
        (out.life * 0.02).floor()
    );
    assert_eq!(
        out.action_effects.warcry_mana_recovery,
        (out.mana * 0.02).floor()
    );
    assert_eq!(
        out.action_effects.presence_death_life_recovery,
        (out.life * 0.03).floor()
    );
    let control = run(&fixture("FireballPlayer", "1169", 1), &lines);
    assert_eq!(control.output().action_effects.warcry_life_recovery, 0.0);
    assert_eq!(control.output().life_regen, out.life_regen);
    let prohibited = run(&warcry, &["Cannot gain Life"]);
    assert_eq!(prohibited.output().action_effects.warcry_life_recovery, 0.0);
}

#[test]
fn conditional_affixes_distinguish_recovery_events() {
    let b = fixture("SeismicCryPlayer", "1169,41905", 1);
    let lines = [
        "Recover 5% of maximum Life when you use a Warcry",
        "Recover 4% of your maximum Mana when an Enemy dies in your Presence",
    ];
    let s = run(&b, &lines);
    let out = s.output();
    assert_eq!(
        out.action_effects.warcry_life_recovery,
        (out.life * 0.07).floor()
    );
    assert_eq!(
        out.action_effects.warcry_mana_recovery,
        (out.mana * 0.02).floor()
    );
    assert_eq!(
        pobr_build::display_value(out, "PresenceDeathManaRecovery"),
        (out.mana * 0.04).floor()
    );
    assert_eq!(
        pobr_build::display_value(out, "MinionRevivalLifeRecovery"),
        (out.life * 0.02).floor()
    );
    assert_eq!(out.mana_regen, run(&b, &[]).output().mana_regen);
    let other = run(&fixture("FireballPlayer", "", 1), &lines);
    assert_eq!(other.output().action_effects.warcry_life_recovery, 0.0);
    let blocked = run(
        &b,
        &[lines[0], lines[1], "Cannot gain Life", "Cannot gain Mana"],
    );
    for stat in [
        "WarcryLifeRecovery",
        "PresenceDeathManaRecovery",
        "MinionRevivalLifeRecovery",
    ] {
        assert_eq!(
            pobr_build::display_value(blocked.output(), stat),
            0.0,
            "{stat}"
        );
    }
}

#[test]
fn conditional_affixes_measure_each_glory_event_without_assuming_a_rate() {
    let mut b = fixture("WarBannerReservationPlayer", "32805,39210,63031", 1);
    let glory = "Skills which require Glory generate 9 Glory every second if you have used a Life Flask Recently";
    let lines = [glory, "20% increased Glory generation for Banner Skills"];
    assert_eq!(
        run(&b, &lines)
            .output()
            .action_effects
            .glory_per_second_after_life_flask,
        0.0
    );
    b.config.raw_inputs.values.insert(
        "conditionUsedLifeFlaskRecently".into(),
        ConfigInputValue::Bool(true),
    );
    let s = run(&b, &lines);
    let out = s.output();
    assert_eq!(out.action_effects.glory_per_second_after_life_flask, 10.8);
    assert_eq!(pobr_build::display_value(out, "GloryPerKill"), 1.2);
    assert_eq!(
        pobr_build::display_value(out, "GloryPerRareOrUniqueInterval"),
        1.2
    );
    assert_eq!(
        pobr_build::display_value(out, "ValourPerRareOrUniqueInterval"),
        4.0
    );
    b.socket_groups[0].main_active_skill = Some(2);
    let reserved = run(&b, &lines);
    for stat in [
        "GloryPerSecondAfterLifeFlask",
        "GloryPerKill",
        "GloryPerRareOrUniqueInterval",
    ] {
        assert_eq!(
            pobr_build::display_value(reserved.output(), stat),
            0.0,
            "{stat}"
        );
    }
}

#[test]
fn planted_banner_uses_the_linked_glory_cost_and_the_reservation_never_refunds_it() {
    let mut banner = fixture(
        "WarBannerReservationPlayer",
        "53367,43791,62455,39210,47490,56388",
        1,
    );
    let lines = [
        "Skills generate 5 Glory when you Warcry",
        "20% increased Glory generation for Banner Skills",
        "10% increased Glory generation",
    ];
    let result = run(&banner, &lines);
    let out = result.output();
    let effects = &out.action_effects;
    assert_eq!(effects.banner_life_recovery, (out.life * 0.08).floor());
    assert_eq!(effects.banner_mana_recovery, (out.mana * 0.08).floor());
    assert!(effects.banner_removes_damaging_ailments);
    assert_eq!(effects.banner_linger, 2.0);
    assert_eq!(effects.banner_expiry_glory, 15.0);
    assert_eq!(effects.valour_per_glory_use, 40.0);
    assert_eq!(effects.glory_per_warcry, 6.5);
    assert_eq!(effects.glory_per_boosted_skill, 1.3);
    banner.socket_groups[0]
        .gem_skills
        .push(pobr_build::build::GemSkillRef {
            skill_id: "SupportDaressosPassionPlayer".into(),
            gem_level: 1,
            enabled: true,
            ..Default::default()
        });
    let linked = run(&banner, &lines);
    assert_eq!(linked.output().action_effects.banner_expiry_glory, 7.5);
    assert_eq!(linked.output().action_effects.valour_per_glory_use, 20.0);
    banner.socket_groups[0].main_active_skill = Some(2);
    let reserved = run(&banner, &lines);
    assert_eq!(reserved.output().action_effects.banner_expiry_glory, 0.0);
    assert_eq!(reserved.output().action_effects.banner_life_recovery, 0.0);
    assert!(
        !reserved
            .output()
            .action_effects
            .banner_removes_damaging_ailments
    );
    assert_eq!(reserved.output().action_effects.glory_per_warcry, 0.0);
}

#[test]
fn meginord_glory_needs_a_recent_life_flask_and_a_glory_cost() {
    let mut banner = fixture("WarBannerReservationPlayer", "", 1);
    let belt = parse_build(
        r#"<PathOfBuilding2><Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
Meginord's Girdle
Rawhide Belt
Implicits: 0
若你近期使用过生命药剂，
需要荣耀的技能每秒产生 10 点荣耀
20% increased Glory generation for Banner Skills
</Item><ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet>
</Items></PathOfBuilding2>"#,
    )
    .unwrap();
    banner.items = belt.items;
    let rate = |b: &Build| {
        run(b, &[])
            .output()
            .action_effects
            .glory_per_second_after_life_flask
    };
    assert_eq!(rate(&banner), 0.0);
    banner.config.raw_inputs.values.insert(
        "conditionUsedLifeFlaskPast8Seconds".into(),
        ConfigInputValue::Bool(true),
    );
    assert_eq!(rate(&banner), 0.0);
    banner.config.raw_inputs.values.clear();
    banner.config.raw_inputs.values.insert(
        "conditionUsedLifeFlaskRecently".into(),
        ConfigInputValue::Bool(true),
    );
    let recent = run(&banner, &[]);
    assert_eq!(
        recent
            .output()
            .action_effects
            .glory_per_second_after_life_flask,
        12.0
    );
    assert!(recent.config().condition("UsedLifeFlaskPast8Seconds"));
    assert!(!recent.config().condition("UsingLifeFlask"));
    banner.socket_groups[0].main_active_skill = Some(2);
    assert_eq!(rate(&banner), 0.0);
}

#[test]
fn sand_in_the_eyes_checks_the_player_immunity_separately() {
    let mut b = fixture("FireballPlayer", "25619", 1);
    let lines = [
        "25% Global chance to Blind Enemies on Hit",
        "Cannot be Blinded while on Full Life",
    ];
    b.config.conditions.insert("FullLife".into(), false);
    let normal = run(&b, &lines);
    assert_eq!(normal.output().effect_terms.self_blind_chance_on_hit, 25.0);
    b.config.conditions.insert("FullLife".into(), true);
    let immune = run(&b, &lines);
    assert!(immune.config().condition("FullLife"));
    assert_eq!(immune.output().effect_terms.self_blind_chance_on_hit, 0.0);
    assert_eq!(
        immune.output().effect_terms.uptime[2],
        normal.output().effect_terms.uptime[2]
    );
}

#[test]
fn conditional_defence_shows_one_event_without_changing_persistent_pools() {
    let b = fixture("FireballPlayer", "60095,25344", 1);
    let base = run(&b, &[]);
    let active = run(
        &b,
        &[
            "Gain Guard for 4 seconds equal to 12% of Damage Blocked",
            "Cannot be Light Stunned by Deflected Hits",
            "4 seconds after being Damaged by an Enemy Hit, take Damage equal to 30% of that Hit's Damage",
        ],
    );
    let out = active.output();
    assert_eq!(base.output().action_effects.guard_on_block_percent, 25.0);
    assert_eq!(out.action_effects.guard_on_block_percent, 37.0);
    assert_eq!(out.action_effects.guard_on_block_duration, 4.0);
    assert_eq!(
        out.action_effects.enemy_stealth_detection_range_modifier,
        -15.0
    );
    assert!(out.action_effects.deflected_hit_light_stun_immunity);
    assert_eq!(out.avoid_stun, base.output().avoid_stun);
    assert_eq!(out.stun_threshold, base.output().stun_threshold);
    assert_eq!(out.action_effects.delayed_enemy_hit_damage_percent, 30.0);
    assert_eq!(out.action_effects.delayed_enemy_hit_damage_delay, 4.0);
    assert_eq!(out.total_ehp_pob2, base.output().total_ehp_pob2);
    assert_eq!(out.life_regen, base.output().life_regen);
    assert!(!active.config().condition("InStealth"));
    let phased = run(&fixture("FireballPlayer", "28153", 1), &[]);
    assert_eq!(
        pobr_build::display_value(phased.output(), "DelayedEnemyHitDamagePercent"),
        30.0
    );
    assert_eq!(
        pobr_build::display_value(phased.output(), "GuardOnBlockDuration"),
        0.0
    );
}

#[test]
fn final_strike_repeat_is_an_option_for_combo_skills_only() {
    let combo = fixture("WolfShredPlayer", "13437", 1);
    let normal = run(&combo, &[]);
    let duplicate = run(
        &combo,
        &["Final Strikes can be performed twice in succession"],
    );
    assert_eq!(
        normal.output().action_effects.final_strikes_in_succession,
        2.0
    );
    assert_eq!(
        duplicate
            .output()
            .action_effects
            .final_strikes_in_succession,
        2.0
    );
    assert_eq!(
        pobr_build::display_value(normal.output(), "TotalDPS"),
        pobr_build::display_value(duplicate.output(), "TotalDPS")
    );
    let other = run(&fixture("SunderPlayer", "13437", 1), &[]);
    assert_eq!(
        other.output().action_effects.final_strikes_in_succession,
        0.0
    );
}

#[test]
fn heavy_blade_caps_only_the_sword_area_from_recent_kills() {
    for mode_effective in [true, false] {
        let test = |skill: &str, weapon: &str, kills: f64| {
            let b=parse_build(&format!(r#"<PathOfBuilding2>
<Build level="79" className="Duelist" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1" enabled="true"><Gem skillId="{skill}" level="15" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="multiplierKilledRecently" number="{kills}"/></Config>
<Tree activeSpec="1"><Spec nodes="27290" treeVersion="1_0"/></Tree>
</PathOfBuilding2>"#)).unwrap();
            let session = calculate_with_data_session(
                &b,
                crate::test_data(),
                &DataOrchestratorOptions {
                    mode_effective,
                    extra_modifier_texts: vec!["20% increased Area of Effect".into()],
                    ..Default::default()
                },
            )
            .unwrap();
            session.output().aoe_area_mod
        };
        let sword = |kills| test("ChargedSlashPlayer", "Shortsword", kills);
        let base = sword(0.0);
        assert_eq!(base, sword(-1.0));
        assert_eq!(base, sword(2.5));
        let partial = sword(4.0);
        let cap = sword(10.0);
        assert!(partial > base && cap > partial, "{base} {partial} {cap}");
        assert_eq!(cap, sword(14.0));
        assert!(((partial - base) / (cap - base) - 0.4).abs() < 1e-6);
        assert_eq!(
            test("FireballPlayer", "Shortsword", 10.0),
            test("FireballPlayer", "Shortsword", 0.0)
        );
        assert_eq!(
            test("SunderPlayer", "Felled Greatclub", 10.0),
            test("SunderPlayer", "Felled Greatclub", 0.0)
        );
    }
}

#[test]
fn boosted_hit_and_aggravate_chances_never_set_enemy_state() {
    let mut attack = fixture("SunderPlayer", "1718,16981,22200,52028", 1);
    let control = run(&attack, &[]);
    assert_eq!(
        control.output().action_effects.boosted_intimidate_chance,
        0.0
    );
    assert_eq!(
        control.output().action_effects.attack_aggravate_chance,
        10.0
    );
    attack.config.raw_inputs.values.insert(
        "conditionSkillIsBoosted".into(),
        ConfigInputValue::Bool(true),
    );
    let active = run(
        &attack,
        &["Boosted Skills have a 50% chance to Intimidate on hit"],
    );
    assert_eq!(
        active.output().action_effects.boosted_intimidate_chance,
        100.0
    );
    assert_eq!(
        active.output().action_effects.boosted_intimidate_magnitude,
        13.0
    );
    assert!(!active.config().condition("EnemyIntimidated"));
    assert!(!active.config().condition("EnemyBleedAggravated"));
    let spell = run(&fixture("FireballPlayer", "1718", 1), &[]);
    assert_eq!(spell.output().action_effects.attack_aggravate_chance, 0.0);
}

#[test]
fn crushing_fear_scales_only_sourced_on_hit_intimidate() {
    let calculate = |nodes, boosted, intimidated| {
        let mut build = fixture("SunderPlayer", nodes, 1);
        for (input, value) in [
            ("conditionSkillIsBoosted", boosted),
            ("conditionEnemyIntimidated", intimidated),
            ("conditionBeenHitRecently", true),
            ("conditionChampionIntimidate", true),
        ] {
            build
                .config
                .raw_inputs
                .values
                .insert(input.into(), ConfigInputValue::Bool(value));
        }
        calculate_with_data_session(
            &build,
            crate::test_data(),
            &DataOrchestratorOptions {
                mode_effective: true,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let on_hit = |session: &CompletedCalculationSession| {
        let effects = &session.output().action_effects;
        (
            effects.boosted_intimidate_chance,
            effects.boosted_intimidate_magnitude,
        )
    };

    let no_source = calculate("7668", true, false);
    assert_eq!(on_hit(&no_source), (0.0, 0.0));
    assert!(!no_source.config().condition("EnemyIntimidated"));

    let control = calculate("16981", true, false);
    let scaled = calculate("16981,7668", true, false);
    assert_eq!(on_hit(&control), (50.0, 13.0));
    assert_eq!(on_hit(&scaled), (50.0, 14.0));
    assert!(!scaled.config().condition("EnemyIntimidated"));

    let configured = calculate("16981", true, true);
    let both = calculate("16981,7668", true, true);
    assert!(both.config().condition("EnemyIntimidated"));
    assert_eq!(on_hit(&both), (50.0, 14.0));
    assert!(configured.output().dps > control.output().dps);
    assert_eq!(scaled.output().dps, control.output().dps);
    assert_eq!(both.output().dps, configured.output().dps);

    let unboosted = calculate("16981,7668", false, true);
    assert_eq!(on_hit(&unboosted), (0.0, 0.0));
}

#[test]
fn trap_order_inherits_hazard_and_trap_chances_without_stacking_positions() {
    let lines = [
        "Hazards have 15% Surpassing Chance to Rearm",
        "Traps have 50% Surpassing Chance to Rearm",
    ];
    let run_for = |id, n| run(&fixture(id, "37688,55114", n), &lines);
    let trap = run_for("FreezingTrapThrowPlayer", 3);
    let v = &trap.output().action_effects;
    // Specialty Sapper adds another 10% to Hazards.
    assert_eq!(v.rearm_chance, 75.0);
    assert_eq!(
        [
            v.first_stealth_trap_rearm_chance,
            v.second_stealth_trap_rearm_chance,
            v.third_stealth_trap_rearm_chance
        ],
        [85.0, 95.0, 115.0]
    );
    let hazard = run_for("ConductiveRunesPlayer", 1);
    assert_eq!(hazard.output().action_effects.rearm_chance, 25.0);
    assert_eq!(
        hazard
            .output()
            .action_effects
            .first_stealth_trap_rearm_chance,
        0.0
    );
    assert_eq!(
        hazard.output().action_effects.additional_hazard_freeze_uses,
        1.0
    );
    assert_eq!(
        hazard
            .output()
            .action_effects
            .additional_hazard_electrocute_uses,
        1.0
    );
    let payload = run_for("FreezingTrapThrowPlayer", 1);
    assert_eq!(payload.output().action_effects.rearm_chance, 0.0);
    assert_eq!(
        payload
            .output()
            .action_effects
            .third_stealth_trap_rearm_chance,
        0.0
    );
}

#[test]
fn spell_repeat_and_echo_chances_scale_dps_without_changing_single_hit_or_repeat_count() {
    let lines = [
        "50% chance to gain an additional random Charge when you gain a Charge",
        "Skills have 13% chance to not remove Charges but still count as consuming them",
    ];
    // Node 10987 (Now and Again):
    // - ascendancy_spell_deja_vu_spell_%_chance_to_reoccur_an_additional_time (20%)
    // - ascendancy_spell_deja_vu_skill_echo_chance_% (20%)
    let fireball = run(&fixture("FireballPlayer", "10987", 1), &lines);
    let fireball_base = run(&fixture("FireballPlayer", "", 1), &lines);
    let nova = run(&fixture("IceNovaPlayer", "10987", 1), &lines);
    let nova_base = run(&fixture("IceNovaPlayer", "", 1), &lines);
    let bone_cage = run(&fixture("BoneCagePlayer", "10987", 1), &lines);
    let bone_cage_base = run(&fixture("BoneCagePlayer", "", 1), &lines);
    let warcry = run(&fixture("SeismicCryPlayer", "10987", 1), &lines);
    let warcry_base = run(&fixture("SeismicCryPlayer", "", 1), &lines);

    assert_eq!(
        fireball.output().action_effects.extra_spell_repeat_chance,
        20.0
    );
    assert_eq!(
        fireball
            .output()
            .action_effects
            .cascadable_spell_echo_chance,
        0.0
    );
    assert_eq!(nova.output().action_effects.extra_spell_repeat_chance, 20.0);
    assert_eq!(
        nova.output().action_effects.cascadable_spell_echo_chance,
        20.0
    );
    assert_eq!(
        bone_cage.output().action_effects.extra_spell_repeat_chance,
        0.0
    );
    assert_eq!(
        bone_cage
            .output()
            .action_effects
            .cascadable_spell_echo_chance,
        20.0
    );
    assert_eq!(
        warcry.output().action_effects.extra_spell_repeat_chance,
        0.0
    );
    assert_eq!(
        warcry.output().action_effects.charge_preservation_chance,
        13.0
    );
    assert_eq!(
        fireball.output().action_effects.charge_preservation_chance,
        0.0
    );
    assert_eq!(
        fireball.output().action_effects.extra_random_charge_chance,
        50.0
    );

    // Repeat count and single-hit damage stay unchanged; DPS scales by expected hits.
    assert_eq!(fireball.output().repeats, fireball_base.output().repeats);
    assert_eq!(
        fireball.output().average_damage,
        fireball_base.output().average_damage
    );
    assert_eq!(
        nova.output().average_damage,
        nova_base.output().average_damage
    );
    assert!(
        (fireball.output().dps - fireball_base.output().dps * 1.20).abs() < 1e-4,
        "Fireball (Multicastable only) should gain +20% DPS: {} vs {}",
        fireball.output().dps,
        fireball_base.output().dps * 1.20
    );
    assert!(
        (nova.output().dps - nova_base.output().dps * 1.40).abs() < 1e-4,
        "Ice Nova (Multicastable + Cascadable) should gain additive +40% DPS: {} vs {}",
        nova.output().dps,
        nova_base.output().dps * 1.40
    );
    assert!(
        (bone_cage.output().dps - bone_cage_base.output().dps * 1.20).abs() < 1e-4,
        "Bone Cage (Cascadable only) should gain +20% DPS: {} vs {}",
        bone_cage.output().dps,
        bone_cage_base.output().dps * 1.20
    );
    assert_eq!(warcry.output().dps, warcry_base.output().dps);

    // Triggered spells cannot Repeat, so triggered Comet gets Echo (+20%) only.
    let triggered_xml = |nodes: &str| {
        parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Sorceress" mainSocketGroup="1"/>
<Skills>
  <Skill mainActiveSkill="2" enabled="true">
    <Gem skillId="MetaCastOnCritPlayer" level="20" enabled="true"/>
    <Gem skillId="CometPlayer" level="20" enabled="true"/>
  </Skill>
  <Skill mainActiveSkill="1" enabled="true">
    <Gem skillId="SparkPlayer" level="20" enabled="true"/>
  </Skill>
</Skills>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
</PathOfBuilding2>"#
        ))
        .unwrap()
    };
    let trig_now_and_again = run(&triggered_xml("10987"), &[]);
    let trig_base = run(&triggered_xml(""), &[]);
    assert!(trig_base.output().dps > 0.0);
    assert_eq!(
        trig_now_and_again
            .output()
            .action_effects
            .extra_spell_repeat_chance,
        0.0
    );
    assert_eq!(
        trig_now_and_again
            .output()
            .action_effects
            .cascadable_spell_echo_chance,
        20.0
    );
    assert!(
        (trig_now_and_again.output().dps - trig_base.output().dps * 1.20).abs() < 1e-4,
        "Triggered Comet should get Echo (+20%) without Repeat: {} vs {}",
        trig_now_and_again.output().dps,
        trig_base.output().dps * 1.20
    );
}

#[test]
fn conditional_affixes_defences_require_their_own_recent_events() {
    let mut b = fixture("FireballPlayer", "43250,26479,63739,46124", 1);
    let lines = [
        "+2000 to Evasion Rating",
        "Gain Deflection Rating equal to 40% of Evasion Rating",
        "Chance to Deflect Hits is Lucky if Stealth has broken Recently",
    ];
    let baseline = run(&b, &lines);
    let base = baseline.output();
    assert!(base.deflect_chance > 0.0 && base.deflect_chance < 95.0);
    assert!(base.avoid_stun < 100.0);
    for key in [
        "conditionHitByColdDamageRecently",
        "conditionHitByFireDamageRecently",
        "conditionStealthBrokenRecently",
        "conditionStunnedRecently",
        "conditionCollectedRemnantRecently",
    ] {
        b.config
            .raw_inputs
            .values
            .insert(key.into(), ConfigInputValue::Bool(true));
    }
    let changed = run(&b, &lines);
    let on = changed.output();
    let adaptive_skin_max_res: f64 = crate::test_data().passive_nodes[&43250]
        .stats
        .iter()
        .find_map(|s| {
            s.strip_prefix('+')
                .and_then(|r| r.split('%').next()?.parse().ok())
        })
        .expect("Adaptive Skin (43250) max resistance bonus");
    assert_eq!(
        on.max_fire_resistance,
        base.max_fire_resistance + adaptive_skin_max_res
    );
    assert_eq!(
        on.max_cold_resistance,
        base.max_cold_resistance + adaptive_skin_max_res
    );
    assert_eq!(on.max_lightning_resistance, base.max_lightning_resistance);
    assert_eq!(on.max_chaos_resistance, base.max_chaos_resistance);
    assert_eq!(on.avoid_stun, 100.0);
    assert_eq!(on.stun_threshold, base.stun_threshold);
    assert!(on.deflect_chance > base.deflect_chance);
    assert!((on.mana_regen - base.mana_regen - on.mana * 0.02).abs() < 0.01);
    assert!((on.life_regen - base.life_regen - on.life * 0.02).abs() < 0.01);
}

#[test]
fn conditional_affixes_shapeshifting_confers_only_the_two_immunities() {
    let mut b = fixture("FireballPlayer", "34617", 1);
    let human = run(&b, &[]);
    assert_eq!(human.output().avoid_bleeding, 0.0);
    assert!(!human.output().maim_immunity);
    b.config
        .raw_inputs
        .values
        .insert("conditionShapeshifted".into(), ConfigInputValue::Bool(true));
    let animal = run(&b, &[]);
    assert_eq!(animal.output().avoid_bleeding, 100.0);
    assert!(animal.output().maim_immunity);
    assert_eq!(animal.output().avoid_poison, human.output().avoid_poison);
}

#[test]
fn intimidate_when_hit_requires_the_current_enemy_and_scales_once() {
    use pobr_data::prelude::ModType;

    let calculate = |plate: &str, nodes: &str, conditions: &[&str]| {
        let (plate, item) = if plate.is_empty() {
            ("Conqueror Plate", 0)
        } else {
            (plate, 1)
        };
        let mut build = parse_build(&format!(
            r#"<PathOfBuilding2><Build level="80" className="Duelist" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{plate}
Implicits: 1
Intimidate enemies when they Hit you
</Item><ItemSet id="1"><Slot name="Body Armour" itemId="{item}"/></ItemSet></Items>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree></PathOfBuilding2>"#
        ))
        .unwrap();
        for &condition in conditions {
            if condition == "HitByThisEnemyRecently" {
                build.config.raw_inputs.values.insert(
                    "conditionHitByThisEnemyRecently".into(),
                    ConfigInputValue::Bool(true),
                );
            } else {
                build.config.conditions.insert(condition.into(), true);
            }
        }
        calculate_with_data_session(
            &build,
            crate::test_data(),
            &DataOrchestratorOptions {
                mode_effective: true,
                ..Default::default()
            },
        )
        .unwrap()
    };

    let hit = "HitByThisEnemyRecently";
    let generic = "EnemyIntimidated";
    let plate = "Conqueror Plate";
    let control = calculate("", "", &[]).output().dps;
    assert!(control > 0.0);
    let cases: [(&str, &str, &[_], f64); 6] = [
        ("", "7668", &[hit], 0.0),
        (plate, "7668", &["HitRecently", "BeenHitRecently"], 0.0),
        (plate, "7668", &[generic], 10.0),
        (plate, "", &[hit], 10.0),
        (plate, "7668", &[hit], 11.0),
        ("Runeforged Conqueror Plate", "7668", &[hit, generic], 11.0),
    ];
    for (plate, nodes, conditions, magnitude) in cases {
        let session = calculate(plate, nodes, conditions);
        let cfg = session.config();
        let enemy_stat = |name| {
            session
                .enemy_mod_db()
                .sum_by_name(ModType::Inc, cfg, &[name])
        };
        assert_eq!(cfg.condition(generic), magnitude > 0.0, "{conditions:?}");
        assert_eq!(enemy_stat("DamageTaken"), magnitude, "{conditions:?}");
        assert_eq!(enemy_stat("Damage"), -magnitude, "{conditions:?}");
        let ratio = session.output().dps / control;
        assert!(
            (ratio - (1.0 + magnitude / 100.0)).abs() < 1e-9,
            "{conditions:?}: {ratio}"
        );
        assert_eq!(
            session.output().action_effects.boosted_intimidate_chance,
            0.0
        );
    }
}

#[test]
fn conditional_affixes_distinguish_killing_blow_history_from_this_hit() {
    let mut b = fixture("FireballPlayer", "44424", 1);
    let base = run(&b, &[]).output().action_rate;
    let death = ["Gain Onslaught for 4 seconds when a Minion Dies"];
    let mut event = |key: &str, value, lines: &[&str]| {
        b.config
            .raw_inputs
            .values
            .insert(key.into(), ConfigInputValue::Bool(value));
        run(&b, lines).output().action_rate
    };
    assert_eq!(event("conditionSkillIsBoosted", true, &death), base);
    assert_eq!(event("conditionKilledRecently", true, &death), base);
    let boosted = event("conditionBoostedKillingBlowPast8Seconds", true, &[]);
    assert!((boosted / base - 1.20).abs() < 1e-6);
    assert_eq!(event("conditionMinionsDiedRecently", true, &death), boosted);
    assert_eq!(
        event("conditionBoostedKillingBlowPast8Seconds", false, &death),
        boosted
    );
    assert_eq!(event("conditionMinionsDiedRecently", false, &death), base);
}

#[test]
fn conditional_affixes_arcane_surge_needs_the_flask_use_and_the_grant() {
    let mut b = fixture("FireballPlayer", "", 1);
    let grant = ["Gain Arcane Surge when you use a Mana Flask"];
    let base = run(&b, &[]);
    b.config.raw_inputs.values.insert(
        "conditionUsedManaFlaskPast8Seconds".into(),
        ConfigInputValue::Bool(true),
    );
    assert_eq!(
        run(&b, &grant).output().action_rate,
        base.output().action_rate
    );
    b.config.raw_inputs.values.insert(
        "conditionJustUsedManaFlask".into(),
        ConfigInputValue::Bool(true),
    );
    assert_eq!(run(&b, &[]).output().action_rate, base.output().action_rate);
    let after = run(&b, &grant);
    assert!(after.output().action_rate > base.output().action_rate);
    assert!(after.output().mana_regen > base.output().mana_regen);
    b.config
        .raw_inputs
        .values
        .insert("buffArcaneSurge".into(), ConfigInputValue::Bool(true));
    assert_eq!(
        run(&b, &grant).output().mana_regen,
        after.output().mana_regen
    );
}

#[test]
fn conditional_affixes_primal_hunger_counts_complete_groups_of_spent_rage() {
    let mut b = fixture("SunderPlayer", "37484", 1);
    for (spent, expected) in [
        (-1.0, 0.0),
        (3.0, 0.0),
        (4.0, 1.0),
        (15.0, 3.0),
        (16.0, 4.0),
    ] {
        b.config.raw_inputs.values.insert(
            "multiplierRageSpentRecently".into(),
            ConfigInputValue::Number(spent),
        );
        let s = run(&b, &[]);
        assert_eq!(s.output().rage_regen_recovery, expected);
        assert_eq!(s.output().rage, 0.0);
    }
}

#[test]
fn conditional_affixes_edits_clear_imported_history_and_recompute_implied_hits() {
    let events = [
        "ActiveBlockedRecently",
        "BeenHitRecently",
        "HitBySpellDamageRecently",
        "BeenSavageHitRecently",
        "TakenFireDamageFromEnemyHitRecently",
        "HitByColdDamageRecently",
        "HitByFireDamageRecently",
        "HitByLightningDamageRecently",
        "StunnedRecently",
        "MinionsDiedRecently",
        "Shapeshifted",
        "Moving",
    ];
    let inputs = events
        .iter()
        .map(|name| format!(r#"<Input name="condition{name}" boolean="true"/>"#))
        .collect::<String>();
    let mut b = parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Duelist" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20"/></Skill></Skills>
<Config>{inputs}</Config>
<Tree activeSpec="1"><Spec nodes="43250,26479,34617" treeVersion="1_0"/></Tree></PathOfBuilding2>"#
    ))
    .unwrap();
    let imported = run(&b, &[]);
    for name in events {
        assert!(imported.config().condition(name), "{name}");
        b.config
            .raw_inputs
            .values
            .insert(format!("condition{name}"), ConfigInputValue::Bool(false));
    }
    let off = run(&b, &[]);
    for name in events {
        assert!(!off.config().condition(name), "{name}");
    }
    b.config.raw_inputs.values.insert(
        "conditionActiveBlockedRecently".into(),
        ConfigInputValue::Number(0.0),
    );
    assert!(!run(&b, &[]).config().condition("ActiveBlockedRecently"));
    assert_eq!(off.output().max_fire_resistance, 75.0);
    assert!(!off.config().condition("BeenHitRecently"));
    assert!(!off.output().maim_immunity);
    assert!(off.output().avoid_stun < 100.0);
    b.config.raw_inputs.values.insert(
        "conditionHitByThisEnemyRecently".into(),
        ConfigInputValue::Bool(true),
    );
    let hit = run(&b, &[]);
    assert!(hit.config().condition("BeenHitRecently"));
    assert!(!hit.config().condition("HitByFireDamageRecently"));
    b.config
        .raw_inputs
        .values
        .remove("conditionHitByThisEnemyRecently");
    b.config
        .conditions
        .insert("HitByThisEnemyRecently".into(), true);
    assert!(run(&b, &[]).config().condition("BeenHitRecently"));
}

#[test]
fn fearful_paralysis_scales_intimidate_once_across_sources() {
    use pobr_data::{item::EquipmentSlot, prelude::ModType};

    let calculate = |nodes, immobilised_by_player, with_plate| {
        let mut build = fixture("FireballPlayer", nodes, 1);
        build.config.raw_inputs.values.insert(
            "conditionImmobilisedThisEnemyRecently".into(),
            ConfigInputValue::Bool(immobilised_by_player),
        );
        build
            .config
            .conditions
            .insert("EnemyImmobilised".into(), true);
        if with_plate {
            let plate = pobr_item::calculation::parse_pob_xml_item(
                "Rarity: NORMAL\nConqueror Plate\nImplicits: 1\nIntimidate enemies when they Hit you",
            )
            .unwrap();
            build = build.set_item(EquipmentSlot::BodyArmour, plate);
            for condition in ["HitByThisEnemyRecently", "EnemyIntimidated"] {
                build.config.conditions.insert(condition.into(), true);
            }
        }
        calculate_with_data_session(
            &build,
            crate::test_data(),
            &DataOrchestratorOptions {
                mode_effective: true,
                ..Default::default()
            },
        )
        .unwrap()
    };

    let control = calculate("22532,7668", false, false).output().dps;
    assert!(control > 0.0);
    for (nodes, immobilised, with_plate, magnitude) in [
        ("22532,7668", false, false, 0.0),
        ("22532", true, false, 10.0),
        ("22532,7668", true, false, 11.0),
        ("22532,7668", true, true, 11.0),
    ] {
        let session = calculate(nodes, immobilised, with_plate);
        let cfg = session.config();
        assert_eq!(
            session
                .mod_db()
                .named("IntimidateThisEnemy")
                .filter(|modifier| modifier.matches(cfg))
                .count(),
            usize::from(immobilised) + usize::from(with_plate)
        );
        let enemy_stat = |name| {
            session
                .enemy_mod_db()
                .sum_by_name(ModType::Inc, cfg, &[name])
        };
        assert_eq!(cfg.condition("EnemyIntimidated"), magnitude > 0.0);
        assert_eq!(enemy_stat("DamageTaken"), magnitude);
        assert_eq!(enemy_stat("Damage"), -magnitude);
        assert!((session.output().dps / control - (1.0 + magnitude / 100.0)).abs() < 1e-9);
    }
}

#[test]
fn season_events_pain_attunement_tracks_life_at_the_hit_not_current_life() {
    let mut b = fixture("FireballPlayer", "55048", 1);
    let base = run(&b, &[]).output().dps;
    b.config.conditions.insert("LowLife".into(), true);
    b.config.conditions.insert("BeenHitRecently".into(), true);
    assert_eq!(run(&b, &[]).output().dps, base);
    b.config.conditions.clear();
    b.config.raw_inputs.values.insert(
        "conditionHitOnLowLifePast8Seconds".into(),
        ConfigInputValue::Bool(true),
    );
    let active = run(&b, &[]);
    assert!(!active.config().condition("LowLife"));
    assert!(!active.config().condition("BeenHitRecently"));
    assert!((active.output().dps / base - 1.2).abs() < 1e-6);
    b.config
        .conditions
        .insert("HitOnLowLifePast8Seconds".into(), true);
    b.config.raw_inputs.values.insert(
        "conditionHitOnLowLifePast8Seconds".into(),
        ConfigInputValue::Bool(false),
    );
    assert_eq!(run(&b, &[]).output().dps, base);
}

#[test]
fn season_events_empowered_attacks_store_impale_damage_without_assuming_an_extraction() {
    let mut b = fixture("Melee2HMacePlayer", "8478", 1);
    let check =
        |build: &Build| pobr_build::display_value(run(build, &[]).output(), "ImpaleDamagePerStack");
    assert_eq!(check(&b), 0.0);
    b.config
        .raw_inputs
        .values
        .insert("conditionEmpowered".into(), ConfigInputValue::Bool(true));
    let s = run(&b, &[]);
    let value = check(&b);
    assert!(value > 0.0);
    assert!((value / s.output().total_hit_avg - 0.30).abs() < 1e-6);
    assert_eq!(
        pobr_build::display_value(s.output(), "ImpalesExtractedPerHit"),
        0.0
    );
    let mut spell = fixture("EtherealKnivesPlayer", "", 1);
    spell.config = b.config.clone();
    let control = check(&spell);
    spell.tree = b.tree;
    assert_eq!(check(&spell), control);
}

#[test]
fn season_events_guard_amounts_do_not_inflate_permanent_hit_pools() {
    let b = fixture("FireballPlayer", "", 1);
    let lines = [
        "Gain Guard equal to 10% of maximum Life for 4 seconds on taking Savage Hit",
        "Sacrifice 10% of maximum Life to gain that much Guard when you Dodge Roll",
        "Gain Guard equal to 10% of missing Energy Shield for 4 seconds when you Dodge Roll",
    ];
    let baseline = run(&b, &[]);
    let session = run(&b, &lines);
    let out = session.output();
    let stat = |key| pobr_build::display_value(out, key);
    assert_eq!(stat("GuardOnSavageHit"), (out.life * 0.1).floor());
    assert_eq!(stat("DodgeRollLifeSacrifice"), (out.life * 0.1).floor());
    assert_eq!(
        stat("DodgeRollGuardFromLife"),
        stat("DodgeRollLifeSacrifice")
    );
    assert_eq!(stat("DodgeRollGuardFromMissingES"), 0.0);
    assert_eq!(out.life, baseline.output().life);
    assert_eq!(out.total_ehp, baseline.output().total_ehp);
    let mut b = b;
    b.config.raw_inputs.values.insert(
        "missingEnergyShieldBeforeDodgeRoll".into(),
        ConfigInputValue::Number(99999.0),
    );
    let over = run(&b, &[lines[2], "+500 to maximum Energy Shield"]);
    assert!(over.output().energy_shield > 0.0);
    assert_eq!(
        pobr_build::display_value(over.output(), "DodgeRollGuardFromMissingES"),
        (over.output().energy_shield * 0.1).floor()
    );
    b.config.raw_inputs.values.insert(
        "missingEnergyShieldBeforeDodgeRoll".into(),
        ConfigInputValue::Number(123.0),
    );
    let partial = run(&b, &[lines[2], "+500 to maximum Energy Shield"]);
    assert_eq!(
        pobr_build::display_value(partial.output(), "DodgeRollGuardFromMissingES"),
        12.0
    );
}

#[test]
fn resource_generation_glory_is_awarded_on_each_two_second_interval() {
    // Stats skill_glory_gain_per_2_seconds, e.g. the 3-Glory passive in
    // PassiveSkills. A banner's plant skill uses Glory; its aura does not.
    let mut banner = fixture("WarBannerReservationPlayer", "", 1);
    let no_glory = fixture("FireballPlayer", "", 1);
    for amount in [1, 3, 5] {
        let line =
            format!("Skills which require [Glory] generate {amount} [Glory] every 2 seconds");
        assert_eq!(
            run(&banner, &[&line])
                .output()
                .action_effects
                .glory_per_two_seconds,
            f64::from(amount)
        );
        assert_eq!(
            run(&no_glory, &[&line])
                .output()
                .action_effects
                .glory_per_two_seconds,
            0.0
        );
    }
    let lines = [
        "Skills which require Glory generate 1 Glory every 2 seconds",
        "Skills which require Glory generate 5 Glory every 2 seconds",
        "20% increased Glory generation for Banner Skills",
    ];
    assert_eq!(
        pobr_build::display_value(run(&banner, &lines).output(), "GloryPerTwoSeconds"),
        7.2
    );
    banner.socket_groups[0].main_active_skill = Some(2);
    assert_eq!(
        pobr_build::display_value(run(&banner, &lines).output(), "GloryPerTwoSeconds"),
        0.0
    );
}

#[test]
fn resource_generation_rage_sources_follow_the_selected_history() {
    let mut build = fixture("Melee2HMacePlayer", "", 1);
    // Stats gain_X_rage_on_ignite_hit, rage_gained_on_life_flask_use,
    // gain_max_rage_on_rage_gain_from_hit_%_chance, and
    // max_rage_+_if_glory_skill_used_in_last_20_seconds.
    let lines = [
        "Gain 1 [Rage] when your [Hit] [Ignite|Ignites] a target",
        "Gain 8 [Rage] when you use a Life [Flask]",
        "4% chance that if you would gain [Rage] on [Hit], you instead gain up to your maximum Rage",
        "+15 maximum [Rage] if you've used a Skill that Requires [Glory] in the past 20 seconds",
        "[Allies] in your [Presence] Regenerate 5 [Rage] per second if you have gained [Rage] [Recently]",
    ];
    let raw = &mut build.config.raw_inputs.values;
    raw.insert("multiplierRage".into(), ConfigInputValue::Number(12.0));
    let baseline = run(&build, &lines);
    let out = baseline.output();
    assert_eq!(out.rage, 12.0);
    assert_eq!(out.resource_generation.rage_on_ignite_hit, 1.0);
    assert_eq!(out.resource_generation.rage_on_life_flask_use, 8.0);
    assert_eq!(out.resource_generation.max_rage_on_hit_chance, 4.0);
    assert_eq!(out.resource_generation.rage_per_second, 0.0);
    assert_eq!(out.resource_generation.ally_rage_regen, 0.0);

    let raw = &mut build.config.raw_inputs.values;
    raw.insert(
        "rageIgnitingHitsPerSecond".into(),
        ConfigInputValue::Number(2.0),
    );
    raw.insert(
        "lifeFlaskUsesPerSecond".into(),
        ConfigInputValue::Number(0.5),
    );
    raw.insert(
        "conditionGainedRageRecently".into(),
        ConfigInputValue::Bool(true),
    );
    let configured = run(&build, &lines);
    let out = configured.output();
    assert_eq!(out.resource_generation.rage_per_second, 6.0);
    assert_eq!(out.resource_generation.ally_rage_regen, 5.0);
    assert_eq!(out.rage, 12.0);
    assert_eq!(
        out.rage_regen_recovery,
        baseline.output().rage_regen_recovery
    );

    build.config.raw_inputs.values.insert(
        "conditionRageOnHitFilledRage".into(),
        ConfigInputValue::Bool(true),
    );
    let full = run(&build, &lines);
    assert_eq!(full.output().rage, 30.0);
    build.config.raw_inputs.values.insert(
        "conditionUsedGlorySkillPast20Seconds".into(),
        ConfigInputValue::Bool(true),
    );
    let raised = run(&build, &lines);
    assert_eq!(raised.output().rage, 45.0);
    assert!(raised.config().condition("HaveMaximumRage"));
    assert!(
        (raised.output().average_damage / full.output().average_damage - 1.45 / 1.30).abs() < 1e-6
    );
}

#[test]
fn resource_generation_power_charge_transition_and_expected_rates() {
    // Redflare Conduit, UniquePowerChargeOnHit1 and
    // shocked_for_4_seconds_on_reaching_maximum_power_charges.
    // The periodic gain is independent of the hit source.
    let lines = [
        "20% chance to gain a Power Charge on Hit",
        "Lose all Power Charges on reaching maximum Power Charges",
        "Shocks you when you reach maximum Power Charges",
        "Gain a Power Charge every Second if you haven't lost Power Charges Recently",
        "Gain an additional Charge when you gain a Charge",
        "+1 to Minimum Power Charges",
    ];
    let mut build = fixture("FireballPlayer", "", 1);
    build
        .config
        .raw_inputs
        .values
        .insert("usePowerCharges".into(), ConfigInputValue::Bool(true));
    build.config.raw_inputs.values.insert(
        "powerChargeHitsPerSecond".into(),
        ConfigInputValue::Number(5.0),
    );
    build.config.raw_inputs.values.insert(
        "conditionNoPowerChargeLossRecently".into(),
        ConfigInputValue::Bool(true),
    );
    let steady = run(&build, &lines);
    assert_eq!(steady.output().charge_power_current, 3.0);
    assert_eq!(
        steady
            .output()
            .resource_generation
            .power_charge_on_hit_chance,
        20.0
    );
    assert_eq!(
        steady.output().resource_generation.charge_per_second[0],
        4.0
    );
    assert!(!steady.config().condition("Shocked"));

    for (seconds, count, rate, shocked) in [
        (0.0, 1.0, 2.0, true),
        (2.0, 3.0, 2.0, true),
        (4.0, 3.0, 4.0, false),
    ] {
        build.config.raw_inputs.values.insert(
            "powerChargeMaximumElapsedSeconds".into(),
            ConfigInputValue::Number(seconds),
        );
        let session = run(&build, &lines);
        assert_eq!(session.output().charge_power_current, count, "{seconds}");
        assert_eq!(
            session.output().resource_generation.charge_per_second[0],
            rate,
            "{seconds}"
        );
        assert_eq!(session.config().condition("Shocked"), shocked, "{seconds}");
        let damage_taken = pobr_build::display_value(session.output(), "PhysicalTakenHitMult");
        let normal = pobr_build::display_value(steady.output(), "PhysicalTakenHitMult");
        assert!((damage_taken / normal - if shocked { 1.20 } else { 1.0 }).abs() < 1e-8);
    }

    // Self-Shock duration and magnitude modifiers scale Redflare Conduit's
    // 4-second window (2 seconds with 50% reduced duration, +12% taken with
    // 40% reduced Shock effect). Immunity prevents the Shock altogether.
    let mut scaled_lines = lines.to_vec();
    scaled_lines.push("50% reduced Shock Duration on you");
    scaled_lines.push("40% reduced effect of Shock on you");
    for (seconds, shocked, mult) in [(1.5, true, 1.12), (2.0, false, 1.0)] {
        build.config.raw_inputs.values.insert(
            "powerChargeMaximumElapsedSeconds".into(),
            ConfigInputValue::Number(seconds),
        );
        let session = run(&build, &scaled_lines);
        assert_eq!(session.config().condition("Shocked"), shocked, "{seconds}");
        let damage_taken = pobr_build::display_value(session.output(), "PhysicalTakenHitMult");
        let normal = pobr_build::display_value(steady.output(), "PhysicalTakenHitMult");
        assert!((damage_taken / normal - mult).abs() < 1e-8);
    }
    build.config.raw_inputs.values.insert(
        "powerChargeMaximumElapsedSeconds".into(),
        ConfigInputValue::Number(0.0),
    );
    let mut immune_lines = lines.to_vec();
    immune_lines.push("Immune to Shock");
    let immune = run(&build, &immune_lines);
    assert!(!immune.config().condition("Shocked"));

    // Stats chance_to_gain_1_more_frenzy_charge_% and
    // chance_to_gain_1_more_charge_% (1..99% and 100% branches).
    build.config.raw_inputs.values.insert(
        "frenzyChargeGainsPerSecond".into(),
        ConfigInputValue::Number(2.0),
    );
    for (line, rate) in [
        (
            "15% chance when you gain a Frenzy Charge to gain an additional Frenzy Charge",
            2.3,
        ),
        (
            "25% chance when you gain a Charge to gain an additional Charge",
            2.5,
        ),
        (
            "50% chance when you gain a Frenzy Charge to gain an additional Frenzy Charge",
            3.0,
        ),
        (
            "50% chance when you gain a [Charges|Frenzy Charge] to gain an additional [Charges|Frenzy Charge]",
            3.0,
        ),
    ] {
        assert_eq!(
            run(&build, &[line])
                .output()
                .resource_generation
                .charge_per_second[1],
            rate
        );
    }
}

#[test]
fn resource_generation_darkness_and_retained_stacks_from_game_passives() {
    // Dark Fortune (63282) renders base_darkness_regeneration_per_minute / 60.
    // Soul Collector (29307) and Reaper's Touch (12799) specify Power-based gains.
    let mut build = fixture("FireballPlayer", "63282,29307,12799", 1);
    build
        .config
        .raw_inputs
        .values
        .insert("killstreakStacks".into(), ConfigInputValue::Number(60.0));
    build
        .config
        .raw_inputs
        .values
        .insert("reapersTouchStacks".into(), ConfigInputValue::Number(4.0));
    let session = run(&build, &[]);
    let stats = &session.output().resource_generation;
    assert_eq!(stats.darkness_regen, 3.0);
    assert_eq!(session.output().maximum_nightguard, None);
    assert_eq!(stats.killstreak, 60);
    assert_eq!(stats.reapers_touch, 4);
    // Synthetic thresholds exercise the KillstreakThresholds contract without
    // copying milestone rewards from the unpublished owner package.
    assert_eq!(
        stats
            .reached_killstreak_rewards(&[(20, "stat"), (60, "buff"), (61, "later")])
            .copied()
            .collect::<Vec<_>>(),
        ["stat", "buff"]
    );
    build.tree.allocated_nodes.clear();
    let no_source = run(&build, &[]);
    assert_eq!(no_source.output().resource_generation.darkness_regen, 0.0);
    assert_eq!(no_source.output().resource_generation.killstreak, 0);
    assert_eq!(no_source.output().resource_generation.reapers_touch, 0);
}

#[test]
fn resource_generation_recent_rage_supports_only_allies_in_presence() {
    // PassiveSkills ally Rage regeneration uses the owner's recent gain,
    // but the recipient's own stated Rage (1% more attack damage per Rage).
    let mut build = fixture("RaiseZombiePlayer", "", 1);
    let lines =
        ["Allies in your Presence Regenerate 5 Rage per second if you have gained Rage Recently"];
    build.config.raw_inputs.values.insert(
        "multiplierMinionRage".into(),
        ConfigInputValue::Number(12.0),
    );
    let inactive = run(&build, &lines);
    let baseline = inactive.output().minions[0].dps;
    assert!(baseline > 0.0);

    build.config.raw_inputs.values.insert(
        "conditionGainedRageRecently".into(),
        ConfigInputValue::Bool(true),
    );
    let active = run(&build, &lines);
    assert!((active.output().minions[0].dps / baseline - 1.12).abs() < 1e-8);
    assert_eq!(active.output().rage, 0.0);

    build
        .config
        .multipliers
        .insert("MinionPresenceCount".into(), 0.0);
    assert_eq!(run(&build, &lines).output().minions[0].dps, baseline);
}
