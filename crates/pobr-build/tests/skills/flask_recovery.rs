//! Life Flask recipients and restrictions reach the real utility calculation.

use pobr_build::SessionDetailExt;
use pobr_build::display::extract_display_values;
use pobr_build::usage::{LineStatus, ModifierStatus, line_usage};
use pobr_build::{DataOrchestratorOptions, diagnose, parse_build};

#[test]
fn reverie_and_azmeri_use_equipped_flask_bases() {
    let data = crate::test_data();
    for rarity in ["NORMAL", "UNIQUE"] {
        for selected in [false, true] {
            for azmeri in [false, true] {
                let nodes = if azmeri { "47312" } else { "" };
                let name = if rarity == "UNIQUE" {
                    "Fixture Unique\n"
                } else {
                    ""
                };
                let xml = format!(
                    r#"<PathOfBuilding2>
<Build level="80" className="Huntress" ascendClassName="Amazon"/>
<Config><Input name="resistancePenalty" number="0"/></Config>
<Tree activeSpec="1"><Spec nodes="{nodes}" treeVersion="1_0"/></Tree>
<Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
Reverie
Shaman Mantle
Implicits: 0
Cannot use Life Flasks
Non-Unique Life Flasks apply their Effects constantly
Recovery from Life Flasks cannot be Instant
Recovery from your Life Flasks cannot be applied to anything other than you
45% less Life Flask Recovery
</Item>
<Item id="2">Rarity: {rarity}
{name}Ultimate Life Flask
Implicits: 0
50% of Recovery applied Instantly
+40% to Fire Resistance during effect
</Item>
<Item id="3">Rarity: NORMAL
Ultimate Mana Flask
Implicits: 0
50% of Recovery applied Instantly
</Item>
<ItemSet id="1">
<Slot name="Body Armour" itemId="1"/>
<Slot name="Flask 1" itemId="2" active="{selected}"/>
<Slot name="Flask 2" itemId="3" active="true"/>
</ItemSet></Items>
</PathOfBuilding2>"#
                );
                let build = parse_build(&xml).unwrap();
                let diagnosis =
                    diagnose(&build, data, &DataOrchestratorOptions::default()).unwrap();
                let out = diagnosis.session.output();
                let near = |stat: &str, expected: f64| {
                    let actual = out.utility_stats[stat];
                    assert!(
                        (actual - expected).abs() < 1e-8,
                        "{stat}: {actual} != {expected}, {rarity}, selected={selected}, azmeri={azmeri}"
                    );
                };
                // Real 0.5.5.5 bases: Ultimate Life = 920 / 3s, Mana = 310 / 3s.
                near("Flask1Recovery", 506.0);
                near("Flask1RecoveryPerSecond", 506.0 / 3.0);
                near("Flask1InstantRecovery", 0.0);
                near("Flask1Uses", 0.0);
                near("Flask2Uses", 7.0);
                near("Flask1ManaRecovery", if azmeri { 506.0 } else { 0.0 });
                near("Flask1ManaInstantRecovery", 0.0);
                near("Flask2LifeRecovery", if azmeri { 310.0 } else { 0.0 });
                near(
                    "Flask2LifeInstantRecovery",
                    if azmeri { 155.0 } else { 0.0 },
                );
                assert_eq!(
                    diagnosis.session.config().condition("UsingLifeFlask"),
                    rarity != "UNIQUE"
                );
                // Campaign rewards also contribute FireResistance. Isolate
                // the flask's merged payload rather than the character total.
                let flask_fire: f64 = diagnosis
                    .session
                    .mods_named("FireResistance")
                    .iter()
                    .filter(|modifier| {
                        modifier
                            .origin
                            .as_ref()
                            .is_some_and(|origin| origin.source_id.id == "flask.flask1")
                    })
                    .filter_map(|modifier| modifier.value.as_number())
                    .sum();
                assert_eq!(flask_fire, if rarity == "UNIQUE" { 0.0 } else { 40.0 });
                let usage = line_usage(&diagnosis, &build, data);
                let carrier = usage
                    .lines
                    .iter()
                    .filter(|row| row.source_id.as_deref() == Some("flask.flask1"))
                    .flat_map(|row| &row.modifiers)
                    .find(|modifier| {
                        matches!(modifier.name.as_str(), "FlaskBuff" | "InactiveFlaskBuff")
                    })
                    .expect("flask payload");
                assert_eq!(
                    carrier.status,
                    if rarity == "UNIQUE" {
                        ModifierStatus::Inactive
                    } else {
                        ModifierStatus::Applied
                    },
                    "{rarity} selected={selected}: {carrier:?}"
                );
                let row = usage.lines.iter().find(|row| row.text.as_deref() == Some("Recovery from your Life Flasks cannot be applied to anything other than you")).unwrap();
                assert_eq!(row.status, LineStatus::Inactive, "{row:?}");
                assert!(row.modifiers[0].read_gate.is_some());
            }
        }
    }
}

#[test]
fn companion_flask_recovery_is_a_single_use_of_the_equipped_life_flask() {
    let data = crate::test_data();
    let run = |nodes: &str, skill: &str, restriction: &str| {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Druid" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20"/></Skill></Skills>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
<Config><Input name="conditionLowLife" boolean="true"/></Config>
<Items activeItemSet="1">
<Item id="1">Rarity: MAGIC
Saturated Ultimate Life Flask
Quality: +20%
Implicits: 0
50% of Recovery applied Instantly
</Item>
<Item id="2">Rarity: NORMAL
Ultimate Mana Flask
Implicits: 0
</Item>
<ItemSet id="1"><Slot name="Flask 1" itemId="1" active="false"/>
<Slot name="Flask 2" itemId="2" active="false"/></ItemSet>
</Items></PathOfBuilding2>"#
        ))
        .unwrap();
        let mut options = DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "45% less Life Flask Recovery".into(),
                "50% increased Life Recovery Rate".into(),
            ],
            ..Default::default()
        };
        if !restriction.is_empty() {
            options.extra_modifier_texts.push(restriction.into());
        }
        let diagnosis = diagnose(&build, data, &options).unwrap();
        let usage = line_usage(&diagnosis, &build, data);
        (diagnosis.session, usage)
    };
    let (plain, _) = run("", "WolfPackPlayer", "");
    let (grant, _) = run("60992", "WolfPackPlayer", "");
    let (both, usage) = run("60992,33255", "WolfPackPlayer", "");
    let (other_minion, _) = run("60992", "SummonSkeletalWarriorsPlayer", "");
    let id = "Flask1CompanionLifeRecoveryOnUse";
    let stats = &both.output().utility_stats;
    // DAT Flasks: 920 Life * 1.20 quality * 0.55 flask recovery.
    // Only the player's gradual half gets the player's 50% recovery rate.
    assert!((stats[id] - 607.2).abs() < 1e-8);
    assert!((stats["Flask1Recovery"] - 759.0).abs() < 1e-8);
    assert!(!stats.contains_key("Flask2CompanionLifeRecoveryOnUse"));
    assert!(!plain.output().utility_stats.contains_key(id));
    assert!(!other_minion.output().minions.is_empty());
    assert!(!other_minion.output().utility_stats.contains_key(id));
    assert_eq!(stats, &grant.output().utility_stats);
    assert_eq!(both.output().life_regen, plain.output().life_regen);
    assert!(both.config().assume_low_life);
    assert!(!both.config().condition("UsingLifeFlask"));
    assert!(!both.config().condition("UsedLifeFlaskPast8Seconds"));
    let displayed = extract_display_values(both.output());
    assert_eq!(
        displayed
            .iter()
            .find(|stat| stat.id.as_str() == id)
            .unwrap()
            .value,
        stats[id]
    );
    assert!(both.derived_detail(id).is_some());

    for (node, status) in [
        ("node.60992", LineStatus::Applied),
        // Emergency Aid is modelled behind conditionCompanionReachedLowLife (off by default).
        ("node.33255", LineStatus::Inactive),
    ] {
        let row = usage
            .lines
            .iter()
            .find(|row| row.source_id.as_deref() == Some(node))
            .unwrap();
        assert_eq!(row.status, status, "{row:?}");
    }

    for restriction in [
        "Cannot use Life Flasks",
        "Recovery from your Life Flasks cannot be applied to anything other than you",
    ] {
        let (blocked, _) = run("60992", "WolfPackPlayer", restriction);
        assert_eq!(blocked.output().utility_stats[id], 0.0, "{restriction}");
        assert_eq!(
            blocked.output().utility_stats["Flask1Recovery"],
            stats["Flask1Recovery"]
        );
    }
}

#[test]
fn azmeri_brew_shares_mana_flask_life_recovery_once_with_companions() {
    let data = crate::test_data();
    for (nodes, flask_mod, self_only, uses, share) in [
        ("60992", "", false, 7.0, None),
        ("47312", "", false, 7.0, None),
        ("47312,60992", "", false, 7.0, Some(310.0)),
        ("47312,60992", "", true, 7.0, Some(310.0)),
        (
            "47312,60992",
            "This Flask cannot be Used but applies its Effect constantly",
            false,
            0.0,
            Some(0.0),
        ),
        (
            "47312,60992",
            "700% increased Charges used",
            false,
            0.0,
            Some(0.0),
        ),
    ] {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Huntress" ascendClassName="Amazon"/>
<Skills><Skill><Gem skillId="WolfPackPlayer" level="20"/></Skill></Skills>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Ultimate Mana Flask
Implicits: 0
{flask_mod}
</Item><ItemSet id="1"><Slot name="Flask 2" itemId="1" active="false"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let mut options = DataOrchestratorOptions::default();
        if self_only {
            options.extra_modifier_texts.push(
                "Recovery from your Life Flasks cannot be applied to anything other than you"
                    .into(),
            );
        }
        let session = pobr_build::calculate_with_data_session(&build, data, &options).unwrap();
        let out = session.output();
        let stats = &out.utility_stats;
        // BaseItemTypes: 310 recovery, 75 maximum charges and 10 charges per use.
        // The seven available uses and six Wolves do not scale this per-Wolf figure.
        assert_eq!(out.active_minion_limit, 6.0);
        assert_eq!(stats["Flask2ChargesMax"], 75.0);
        assert_eq!(stats["Flask2Uses"], uses);
        assert_eq!(stats["Flask2Recovery"], 310.0);
        assert_eq!(
            stats["Flask2LifeRecovery"],
            if nodes.contains("47312") { 310.0 } else { 0.0 }
        );
        assert_eq!(
            stats.get("Flask2CompanionLifeRecoveryOnUse").copied(),
            share,
            "nodes={nodes}, flask modifier={flask_mod}, self-only={self_only}"
        );
    }
}

#[test]
fn unselected_flask_without_constant_effect_is_not_an_applied_payload() {
    let data = crate::test_data();
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch"/>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Ultimate Life Flask
Implicits: 0
+40% to Fire Resistance during effect
</Item><ItemSet id="1"><Slot name="Flask 1" itemId="1" active="false"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let diagnosis = diagnose(&build, data, &Default::default()).unwrap();
    let usage = line_usage(&diagnosis, &build, data);
    let carrier = usage
        .lines
        .iter()
        .flat_map(|row| &row.modifiers)
        .find(|modifier| modifier.name == "InactiveFlaskBuff")
        .unwrap();
    assert_eq!(carrier.status, ModifierStatus::Inactive, "{carrier:?}");
    assert!(carrier.read_gate.is_some());
    assert!(carrier.used_in.is_empty());
    assert!(!diagnosis.session.config().condition("UsingLifeFlask"));
}

#[test]
fn arakaalis_gift_uses_equipped_flask_amounts_and_preserves_a_missing_flask_diagnostic() {
    let data = crate::test_data();
    for (mana_id, life_restored, mod_status) in [
        (4, 204.6, ModifierStatus::Applied),
        (0, 0.0, ModifierStatus::Inactive),
    ] {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Huntress"/>
<Items activeItemSet="1">
<Item id="1">Rarity: UNIQUE
Belly of the Beast
Explorer Armour
Implicits: 0
Life Recovery from Flasks is instant
</Item>
<Item id="2">Rarity: UNIQUE
The Gnashing Sash
Wide Belt
Implicits: 0
Life Recovery from Flasks can Overflow Maximum Life
</Item>
<Item id="3">Rarity: NORMAL
Ultimate Life Flask
Implicits: 0
</Item>
<Item id="4">Rarity: NORMAL
Ultimate Mana Flask
Quality: +20%
Implicits: 0
50% of Recovery applied Instantly
</Item>
<Item id="5">Rarity: UNIQUE
Arakaali's Gift
Antidote Charm
Implicits: 0
Recover Life equal to 55% of Mana Flask's Recovery Amount when used
Recover Mana equal to 16% of Life Flask's Recovery Amount when used
</Item>
<ItemSet id="1">
<Slot name="Body Armour" itemId="1"/>
<Slot name="Belt" itemId="2"/>
<Slot name="Charm 1" itemId="5" active="false"/>
<Slot name="Flask 1" itemId="3" active="false"/>
<Slot name="Flask 2" itemId="{mana_id}" active="false"/>
</ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let diagnosis = diagnose(
            &build,
            data,
            &DataOrchestratorOptions {
                extra_modifier_texts: vec!["45% less Life Flask Recovery".into()],
                ..Default::default()
            },
        )
        .unwrap();
        let stats = &diagnosis.session.output().utility_stats;
        let near = |id: &str, expected: f64| {
            let actual = stats[id];
            assert!(
                (actual - expected).abs() < 1e-8,
                "{id}: {actual} != {expected}"
            );
        };
        // DAT Flasks: Ultimate Life = 920, Ultimate Mana = 310. The
        // item's recovery amount reflects quality and local modifiers.
        near("Flask1Recovery", 506.0);
        near("Flask1InstantRecovery", 506.0);
        assert_eq!(stats["Flask1RecoveryPerSecond"], 0.0);
        assert_eq!(stats["Flask1LifeRecoveryCanOverflow"], 1.0);
        if mana_id != 0 {
            near("Flask2InstantRecovery", 186.0);
            assert!(!stats.contains_key("Flask2LifeRecoveryCanOverflow"));
        }
        near("Charm1LifeRecoveryOnUse", life_restored);
        near("Charm1ManaRecoveryOnUse", 147.2);
        let usage = line_usage(&diagnosis, &build, data);
        let life_modifier = usage
            .lines
            .iter()
            .flat_map(|row| &row.modifiers)
            .find(|modifier| modifier.name == "LocalUtility:Charm1:UtilityLifeFromManaFlaskPercent")
            .unwrap();
        assert_eq!(life_modifier.status, mod_status, "{life_modifier:?}");
        if mana_id == 0 {
            assert!(life_modifier.read_gate.is_some());
        }
    }
}
