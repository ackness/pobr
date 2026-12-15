use pobr_build::{parse_build, resolve_main_skill_selection};

fn assert_selection(primary: &str, ordered: &[&str]) {
    let data = crate::test_data();
    for (index, expected) in ordered.iter().enumerate() {
        let ordinal = index + 1;
        let xml = format!(
            r#"<PathOfBuilding2><Build className="Witch" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="{ordinal}"><Gem skillId="{primary}" level="20" skillPart="1"/></Skill></Skills>
</PathOfBuilding2>"#
        );
        let code = pobr_build::encode_pob_code(&xml).unwrap();
        let build = parse_build(&pobr_build::decode_pob_code(&code).unwrap()).unwrap();
        assert_eq!(build.socket_groups[0].main_active_skill, Some(ordinal));
        assert_eq!(
            resolve_main_skill_selection(&build, &data),
            Some((0, ordinal, expected.to_string()))
        );
    }
}

#[test]
fn crossbow_display_order_selects_shot_before_ammo() {
    assert_selection(
        "HighVelocityRoundsAmmoPlayer",
        &["HighVelocityRoundsPlayer", "HighVelocityRoundsAmmoPlayer"],
    );
}

#[test]
fn shrapnel_trap_display_order_selects_damage_before_throw() {
    let data = crate::test_data();
    // GemEffects.GrantedEffectDisplayOrder for ShrapnelTrap is [1, 0].
    for (ordinal, expected) in [(1, "ShrapnelTrapPlayer"), (2, "ShrapnelTrapThrowPlayer")] {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2><Build className="Huntress" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="{ordinal}"><Gem gemId="Metadata/Items/Gems/SkillGemShrapnelTrap" skillId="ShrapnelTrapThrowPlayer" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Basket Trap
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
        ))
        .unwrap();
        assert_eq!(
            resolve_main_skill_selection(&build, data),
            Some((0, ordinal, expected.into()))
        );
        let output = pobr_build::calculate_with_data(
            &build,
            data,
            &pobr_build::DataOrchestratorOptions::default(),
        )
        .unwrap();
        if ordinal == 1 {
            assert!(output.dps.is_finite() && output.dps > 0.0);
            assert!(output.action_rate.is_finite() && output.action_rate > 0.0);
        } else {
            assert_eq!(output.dps, 0.0);
        }
    }
}

#[test]
fn trap_display_order_fallback_requires_the_original_effect_links() {
    use pobr_rules::skill_env::EffectLookup;

    let primary = "FreezingTrapThrowPlayer";
    let mut link = crate::test_data().gem_effects[primary].clone();
    link.granted_effect_display_order.clear();
    let mut data = pobr_build::BuildData::empty();
    data.gem_effects.insert(primary.into(), link.clone());
    assert_eq!(data.effect_display_order(primary), &[1, 2, 0]);

    link.granted_effect_display_order = vec![2, 0, 1];
    data.gem_effects.insert(primary.into(), link.clone());
    assert_eq!(data.effect_display_order(primary), &[2, 0, 1]);

    link.granted_effect_display_order.clear();
    link.additional_granted_effect_ids.swap(0, 1);
    data.gem_effects.insert(primary.into(), link);
    assert!(data.effect_display_order(primary).is_empty());
}

#[test]
fn gem_base_id_resolves_before_a_renamed_gem_display_name() {
    let data = crate::test_data();
    let gem_id = "Metadata/Items/Gem/SkillGemGalvanicShards";
    for (attributes, expected) in [
        ("", "ShockburstShardsPlayer"),
        (r#"nameSpec="Galvanic Rounds""#, "ShockburstShardsPlayer"),
        (
            r#"skillId="GalvanicRoundsAmmoPlayer" nameSpec="Galvanic Rounds""#,
            "GalvanicRoundsPlayer",
        ),
    ] {
        let xml = format!(
            r#"<PathOfBuilding2><Build className="Witch" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem gemId="{gem_id}" {attributes} level="19" quality="20"/></Skill></Skills>
</PathOfBuilding2>"#
        );
        let build = parse_build(&xml).unwrap();
        let gem = &build.socket_groups[0].gem_skills[0];
        assert_eq!((gem.gem_level, gem.quality), (19, 20));
        assert_eq!(
            resolve_main_skill_selection(&build, &data),
            Some((0, 1, expected.to_string()))
        );
    }
}

#[test]
fn armour_implosion_deals_half_again_as_much_damage_to_unique_enemies() {
    let data = crate::test_data();
    use pobr_data::monster::EnemyTier;
    let build = parse_build(
        r#"<PathOfBuilding2><Build className="Witch" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="SupportArmourImplosionPlayer" level="20"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let noncritical_hit = |enemy_tier| {
        let options = pobr_build::DataOrchestratorOptions {
            enemy_tier,
            ..pobr_build::DataOrchestratorOptions::against_reference_enemy()
        };
        let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
        session
            .output()
            .damage_components
            .iter()
            .map(|damage| (damage.min + damage.max) / 2.0)
            .sum::<f64>()
    };
    let normal = noncritical_hit(EnemyTier::None);
    let boss = noncritical_hit(EnemyTier::Pinnacle);
    assert!(normal > 0.0);
    assert!((boss / normal - 1.5).abs() < 1e-6, "{boss} / {normal}");
}

#[test]
fn banner_display_order_selects_banner_before_reservation() {
    assert_selection(
        "WarBannerReservationPlayer",
        &["WarBannerPlayer", "WarBannerReservationPlayer"],
    );
}

#[test]
fn mirage_display_order_skips_support_and_selects_spawn_before_meta() {
    assert_selection(
        "MetaMirageArcherPlayer",
        &["MirageArcherSpawnPlayer", "MetaMirageArcherPlayer"],
    );
    assert_selection(
        "MetaMirageDeadeyePlayer",
        &["MirageDeadeyeSpawnPlayer", "MetaMirageDeadeyePlayer"],
    );
}

#[test]
fn selected_crossbow_shots_keep_the_ammo_reload_modifiers() {
    let data = crate::test_data();
    for (primary, reload, bolts) in [
        ("ExplosiveShotAmmoPlayer", 0.8 / 0.7, 1.0),
        ("SiegeCascadeAmmoPlayer", 0.8 / 0.7, 1.0),
        ("GalvanicRoundsAmmoPlayer", 0.8 / 0.8, 19.0),
        ("HailstormRoundsAmmoPlayer", 0.8 / 2.5, 50.0),
    ] {
        let build = crossbow(primary);
        let session = pobr_build::calculate_with_data_session(
            &build,
            &data,
            &pobr_build::DataOrchestratorOptions::default(),
        )
        .unwrap();
        let out = session.output();
        // active_skill_reload_speed_+%_final belongs to the ammo's reload
        // action; base_number_of_crossbow_bolts supplies its magazine.
        assert!(
            (out.reload_time - reload).abs() < 1e-9,
            "{primary}: {}",
            out.reload_time
        );
        let cycle = session.crossbow_reload().unwrap();
        assert_eq!(cycle.effective_bolt_count, bolts);
        assert!((out.action_rate - bolts / (bolts / out.firing_rate + reload)).abs() < 1e-9);
        assert!(out.dps > 0.0);
    }
}

#[test]
fn requiem_fires_without_a_magazine_or_reload() {
    let data = crate::test_data();
    let session = pobr_build::calculate_with_data_session(
        &crossbow("CrossbowRequiemAmmoPlayer"),
        &data,
        &pobr_build::DataOrchestratorOptions::default(),
    )
    .unwrap();
    // crossbow_skill_has_no_ammo: "Does not use Ammunition and can be
    // fired freely until the Requiem ends."
    assert!(session.output().firing_rate > 0.0);
    assert_eq!(session.output().action_rate, session.output().firing_rate);
    assert_eq!(session.output().reload_time, 0.0);
    assert!(session.crossbow_reload().is_none());
}

fn crossbow(primary: &str) -> pobr_build::Build {
    parse_build(&format!(
        r#"<PathOfBuilding2><Build className="Witch" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="{primary}" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
    ))
    .unwrap()
}

#[test]
fn magma_spray_uses_its_fire_base_and_complete_groups_of_shield_defence() {
    let data = crate::test_data();
    let base_armour = data.armour_base("Splintered Tower Shield").unwrap().armour;
    let run = |armour: u32| {
        let local_flat = armour - base_armour;
        let build = parse_build(&format!(
            r#"<PathOfBuilding2><Build level="90" className="Witch"/>
<Skills><Skill mainActiveSkill="2"><Gem skillId="MagmaBarrierPlayer" level="20"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Splintered Tower Shield
Armour: {armour}
Implicits: 0
+{local_flat} to Armour
</Item><ItemSet id="1"><Slot name="Weapon 2" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
        ))
        .unwrap();
        pobr_build::calculate_with_data_session(
            &build,
            &data,
            &pobr_build::DataOrchestratorOptions::default(),
        )
        .unwrap()
    };
    // off_hand_weapon_*_fire_damage = 103–155 at level 20;
    // off_hand_*_added_fire_damage_per_15_shield_armour = 5–7.
    let groups = base_armour / 15;
    let boundary = (groups + 1) * 15;
    let bare = run(base_armour);
    assert!(bare.output().dps > 0.0);
    assert_eq!(
        run(boundary - 1).output().total_hit_avg,
        bare.output().total_hit_avg
    );
    let ratio = run(boundary).output().total_hit_avg / bare.output().total_hit_avg;
    let expected = (129.0 + 6.0 * f64::from(groups + 1)) / (129.0 + 6.0 * f64::from(groups));
    assert!((ratio - expected).abs() < 1e-9, "{ratio}");
}

#[test]
fn granted_periodic_effects_use_their_game_intervals() {
    let data = crate::test_data();
    for (primary, rate) in [
        ("ArchonOfChayulaPlayer", 5.0),
        ("TheStarsAnswerPlayer", 1000.0 / 300.0),
        ("WalkingCalamityPlayer", 1000.0 / 150.0),
    ] {
        let build = parse_build(&format!(r#"<PathOfBuilding2><Build className="Witch" level="90"/>
<Skills><Skill mainActiveSkill="2"><Gem skillId="{primary}" level="20"/></Skill></Skills></PathOfBuilding2>"#)).unwrap();
        for speed in [
            "0% increased Attack and Cast Speed",
            "100% increased Attack and Cast Speed",
        ] {
            let options = pobr_build::DataOrchestratorOptions {
                extra_modifier_texts: vec![speed.into()],
                ..Default::default()
            };
            let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
            // archon_of_chayula_tornado_attack_interval_ms is on the
            // tornado; walking_calamity_spawn_meteor_every_ms is on its parent.
            assert!(
                (session.output().action_rate - rate).abs() < 1e-8,
                "{primary}: {}",
                session.output().action_rate
            );
            assert!(session.output().dps > 0.0);
        }
    }
}

#[test]
fn shockburst_rounds_child_stat_set_index_selects_pulse_set() {
    let data = crate::test_data();
    let base = parse_build(
        r#"<PathOfBuilding2><Build className="Mercenary" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="ShockburstShardsAmmoPlayer" level="20" statSetIndex="nil"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#,
    )
    .unwrap();
    let pulse = parse_build(
        r#"<PathOfBuilding2><Build className="Mercenary" level="90" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="ShockburstShardsAmmoPlayer" level="20" statSetIndex="nil"><StatSetIndex grantedEffect="ShockburstShardsPlayer" index="2"/></Gem></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Makeshift Crossbow
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#,
    )
    .unwrap();
    let opts = pobr_build::DataOrchestratorOptions::default();
    let out_base = pobr_build::calculate_with_data(&base, &data, &opts).unwrap();
    let out_pulse = pobr_build::calculate_with_data(&pulse, &data, &opts).unwrap();
    assert_eq!(out_base.aoe_radius, 0.0);
    assert!(
        out_pulse.aoe_radius > 0.0,
        "expected Pulse statSet AoE radius"
    );
    assert!(
        (out_pulse.total_hit_avg / out_base.total_hit_avg - 0.47 / 0.54).abs() < 1e-3,
        "{} vs {}",
        out_pulse.total_hit_avg,
        out_base.total_hit_avg
    );
}
