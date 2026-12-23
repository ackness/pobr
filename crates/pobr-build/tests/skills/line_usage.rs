//! The ledger of a build's lines (`pobr_build::usage::line_usage`): every line
//! the calculation received is listed once with what became of it, and a line
//! that left no modifier says why.

use pobr_build::SessionDetailExt;
use pobr_build::usage::{LineStatus, LineUsage, ModifierStatus, UsageLine};
use pobr_build::{BuildData, DataOrchestratorOptions, diagnose, parse_build};

use crate::test_data as data;

#[test]
fn loreweave_split_stat_has_one_attributed_ledger_source() {
    use pobr_data::item::EquipmentSlot;

    let data = data();
    let exclusion = "Your other Modifiers to Rarity of Items found do not apply";
    let ordinary = "10% increased Rarity of Items found";
    let life = "+100 to maximum Life";
    let mut build = parse_build(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Loreweave
Ornate Ringmail
Implicits: 0
</Item><Item id="2">Rarity: NORMAL
Golden Charm
Implicits: 0
</Item><Item id="3">Rarity: NORMAL
Heavy Belt
Implicits: 1
Has 3 Charm Slots
</Item><ItemSet id="1"><Slot name="Body Armour" itemId="1"/><Slot name="Charm 3" itemId="2" active="true"/><Slot name="Belt" itemId="3"/></ItemSet></Items>
</PathOfBuilding2>"#).unwrap();
    for rarity in [
        "84% increased Rarity of Items found",
        "84% increased [Rarity] of Items found",
    ] {
        let raw = vec![
            ordinary.into(),
            rarity.into(),
            exclusion.into(),
            life.into(),
        ];
        build
            .items
            .get_mut(&EquipmentSlot::BodyArmour)
            .unwrap()
            .modifier_texts = raw.clone();
        let combined = format!("{rarity}\n{exclusion}");
        for options in [DataOrchestratorOptions::default()] {
            let diagnosis = diagnose(&build, &data, &options).unwrap();
            assert!((diagnosis.session.output().effective_loot_rarity_mod - 1.84).abs() < 1e-9);
            assert_eq!(build.items[&EquipmentSlot::BodyArmour].modifier_texts, raw);
            let usage = pobr_build::usage::line_usage(&diagnosis, &build, &data);
            let paired = line(&usage, "item.bodyarmour.explicit", &combined);
            assert_eq!(paired.source_kind.as_deref(), Some("ItemAffix"));
            assert_eq!(paired.status, LineStatus::Applied);
            assert_eq!(paired.modifiers.len(), 2);
            assert!(
                paired
                    .modifiers
                    .iter()
                    .all(|m| m.status == ModifierStatus::Applied)
            );
            assert!(!usage.lines.iter().any(|l| l.source_id.as_deref()
                == Some("item.bodyarmour.explicit")
                && matches!(l.text.as_deref(), Some(t) if t == rarity || t == exclusion)));
            assert_eq!(
                line(&usage, "item.bodyarmour.explicit", ordinary).status,
                LineStatus::Inactive
            );
            assert_eq!(
                line(&usage, "item.bodyarmour.explicit", life).status,
                LineStatus::Applied
            );
            let charm = usage
                .lines
                .iter()
                .find(|l| {
                    l.source_id.as_deref() == Some("flask.charm3")
                        && l.modifiers.iter().any(|m| m.name == "LootRarity")
                })
                .unwrap();
            assert_eq!(charm.status, LineStatus::Inactive);
            for modifier in diagnosis.session.mod_db().named("LootRarityExclusive") {
                let origin = modifier.origin.as_ref().unwrap();
                assert_eq!(origin.source_id.id, "item.bodyarmour.explicit");
                assert_eq!(origin.raw_text.as_deref(), Some(combined.as_str()));
                assert_eq!(origin.slot.as_deref(), Some("bodyarmour"));
            }
        }
    }
    // The same bounded helper records and ingests the negative cases too.
    for (implicit, explicit) in [
        (vec![], vec![exclusion, life]),
        (
            vec![],
            vec!["84% increased Rarity of Items found", life, exclusion],
        ),
        (
            vec![],
            vec![
                "84% increased Rarity of Items found while on Low Life",
                exclusion,
                life,
            ],
        ),
        (
            vec![],
            vec![
                "Minions have 84% increased Rarity of Items found",
                exclusion,
                life,
            ],
        ),
        (
            vec!["84% increased Rarity of Items found"],
            vec![exclusion, life],
        ),
    ] {
        let armour = build.items.get_mut(&EquipmentSlot::BodyArmour).unwrap();
        armour.implicit_texts = implicit.iter().map(|s| (*s).into()).collect();
        armour.modifier_texts = explicit.iter().map(|s| (*s).into()).collect();
        let diagnosis = diagnose(&build, &data, &DataOrchestratorOptions::default()).unwrap();
        assert_eq!(
            diagnosis
                .session
                .mod_db()
                .named("LootRarityExclusive")
                .count(),
            0
        );
        let usage = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        assert_eq!(
            line(&usage, "item.bodyarmour.explicit", exclusion).status,
            LineStatus::Unparsed
        );
        for (source, texts) in [
            ("item.bodyarmour.implicit", implicit),
            ("item.bodyarmour.explicit", explicit),
        ] {
            for text in texts {
                line(&usage, source, text);
            }
        }
    }
}

#[test]
fn prosperos_blade_gates_both_coins_and_retains_the_imported_items() {
    use pobr_build::api::encode::encode_build_json;
    use pobr_build::{decode_pob_code, import_build};
    use serde_json::json;

    // has_ascendancy_assassin_contracts (1053). AssassinCoinCoalStoker1
    // grants 10-12% all resistances and AssassinCoinPrefixFireResistance1
    // grants 6-10% Fire Resistance (base/mods.json).
    let data = data();
    let game = pobr_gamedata::GameData::new(pobr_gamedata::current_data_dir());
    let all = "+10% to all Elemental Resistances";
    let fire = "+6% to Fire Resistance";
    let coin = |stat| format!("Rarity: MAGIC\nProspero's Coin\nImplicits: 0\n{stat}");
    let code = encode_build_json(
        &json!({
            "character": {"level": 80, "class_name": "Shadow", "ascendancy_name": "Assassin"},
            "tree_version": "1_0", "allocated_nodes": [1053],
            "items": [{"slot":"coin1", "text":coin(all)}, {"slot":"coin2", "text":coin(fire)}]
        })
        .to_string(),
        || Ok(data),
        || Ok(&game),
        str::to_owned,
    )
    .unwrap();
    let xml = decode_pob_code(&code).unwrap();
    let imported = import_build(&xml).unwrap();
    assert!(imported.report.unmodelled_slots.is_empty());
    assert!(imported.report.skipped_items.is_empty());
    let raw = pobr_build::xml_build::parse_raw_items_view(&xml).unwrap();
    assert_eq!(
        raw.equipped
            .iter()
            .map(|(slot, text)| (slot.as_str(), text.trim()))
            .collect::<Vec<_>>(),
        [
            ("coin1", coin(all).as_str()),
            ("coin2", coin(fire).as_str())
        ]
    );
    let mut build = imported.build;
    let run = |build: &pobr_build::Build| {
        let diagnosis = diagnose(build, data, &Default::default()).unwrap();
        let usage = pobr_build::usage::line_usage(&diagnosis, build, data);
        let out = diagnosis.session.output();
        (out.fire_resistance, out.cold_resistance, usage)
    };
    let (active_fire, active_cold, usage) = run(&build);
    for text in [
        "Unlocks: Soul Contracts",
        "[Rarity|Unique] Bosses drop Prospero's Coins when slain",
    ] {
        assert_eq!(line(&usage, "node.1053", text).status, LineStatus::NoEffect);
    }
    let unlock = line(
        &usage,
        "node.1053",
        "You can equip up to 2 Prospero's Coins",
    );
    assert_eq!(unlock.modifiers[0].status, ModifierStatus::Outside);
    build.tree.allocated_nodes.clear();
    let (locked_fire, locked_cold, locked) = run(&build);
    assert_eq!(active_fire - locked_fire, 16.0);
    assert_eq!(active_cold - locked_cold, 10.0);
    for (source, text) in [("item.coin1.explicit", all), ("item.coin2.explicit", fire)] {
        assert_eq!(line(&usage, source, text).status, LineStatus::Applied);
        assert_eq!(line(&locked, source, text).status, LineStatus::Inactive);
    }
    assert_eq!(build.items.len(), 2);

    // The slot and the item class must both match. Neither an empty slot
    // nor unrelated equipment in it should supply a bonus.
    let mut invalid =
        parse_build(&xml.replace("Prospero's Coin\nImplicits:", "Gold Ring\nImplicits:")).unwrap();
    assert_eq!(run(&invalid).0, locked_fire);
    invalid.items.clear();
    assert_eq!(run(&invalid).0, locked_fire);
}

#[test]
fn structure_flags_report_real_passive_consumers_without_hiding_other_sources() {
    let data = data();
    for (node, skill, weapon, name, text) in [
        (
            34785,
            "FireballPlayer",
            "",
            "AdditionalRingSlot",
            "+1 Ring Slot",
        ),
        (
            14429,
            "FlashGrenadePlayer",
            "Tense Crossbow",
            "GemlingQuality",
            "Gem Quality grants Socketed Skills an additional effect",
        ),
    ] {
        let run = |allocated: bool, extra: bool, ring: bool| {
            let nodes = if allocated {
                node.to_string()
            } else {
                String::new()
            };
            let mut build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="{nodes}"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" quality="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Ring
Gold Ring
Implicits: 0
+100 to maximum Life
</Item><Item id="2">Rarity: NORMAL
{weapon}
Implicits: 0
</Item><ItemSet id="1"><Slot name="Ring 3" itemId="1"/><Slot name="Weapon 1" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap();
            if !ring {
                build.items.remove(&pobr_data::item::EquipmentSlot::Ring3);
            }
            let options = DataOrchestratorOptions {
                extra_modifier_texts: if extra { vec![text.into()] } else { vec![] },
                ..Default::default()
            };
            let diagnosis = diagnose(&build, &data, &options).unwrap();
            let usage = pobr_build::usage::line_usage(&diagnosis, &build, &data);
            (diagnosis, usage)
        };
        let (baseline, _) = run(false, false, true);
        let (active, usage) = run(true, false, true);
        assert!(!active.unread_modifiers.iter().any(|m| m.name == name));
        let modifier = usage
            .lines
            .iter()
            .flat_map(|line| &line.modifiers)
            .find(|m| m.name == name)
            .unwrap();
        assert_eq!(modifier.status, ModifierStatus::Outside);
        assert!(
            modifier
                .reason
                .as_deref()
                .unwrap()
                .contains("skill::resolve::")
        );
        if name == "AdditionalRingSlot" {
            let parsed = pobr_rules::parse::mod_parser::parse_mod_engine(
                text,
                data.parser_rules.as_deref().unwrap(),
            );
            assert!(
                parsed.special_meta.is_none(),
                "the historical special must not win"
            );
            assert_eq!(parsed.mods.len(), 1);
            assert_eq!(parsed.mods[0].name.as_str(), name);
            assert_eq!(parsed.mods[0].source.as_deref(), Some(text));
            let (without_ring, _) = run(true, false, false);
            assert!(active.session.output().life > without_ring.session.output().life);
        } else {
            assert!(
                active.session.output().total_hit_avg > baseline.session.output().total_hit_avg
            );
            assert!(
                active.session.mod_db().iter_mods().any(|m| m
                    .name
                    .as_str()
                    .ends_with("DamageGainAsLightning")
                    && m.value.as_number() == Some(10.0))
            );
        }
        // The preprocessing readers do not consume a custom flag merely
        // because its name/text matches an implemented passive feature.
        for allocated in [false, true] {
            let (fake, usage) = run(allocated, true, true);
            assert!(fake.unread_modifiers.iter().any(|m| m.name == name));
            if name == "AdditionalRingSlot" && !allocated {
                let (without_ring, _) = run(false, true, false);
                assert_eq!(
                    fake.session.output().life,
                    without_ring.session.output().life
                );
            }
            let custom = usage
                .lines
                .iter()
                .filter(|line| line.source_kind.as_deref() != Some("PassiveNode"))
                .flat_map(|line| &line.modifiers)
                .find(|m| m.name == name)
                .unwrap();
            assert_eq!(custom.status, ModifierStatus::Unread);
        }
    }
}

/// A Witch casting Fireball, wearing a body armour and an amulet with
/// `armour` and `amulet` lines, with node 20686 (“+5% to Quality of all
/// Skills”) allocated.
fn ledger(data: &BuildData, armour: &[&str], amulet: &[&str]) -> LineUsage {
    let xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" ascendClassName="None" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="20686"/></Tree>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1"><Gem skillId="FireballPlayer" level="20" quality="0" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Shell
Rusted Cuirass
Implicits: 0
{}
</Item><Item id="2">Rarity: RARE
Test Beads
Gold Amulet
Implicits: 0
{}
</Item><ItemSet id="1"><Slot name="Body Armour" itemId="1"/><Slot name="Amulet" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#,
        armour.join("\n"),
        amulet.join("\n")
    );
    let build = parse_build(&xml).expect("parse synthetic build");
    let diagnosis = diagnose(&build, data, &DataOrchestratorOptions::default()).expect("diagnose");
    pobr_build::usage::line_usage(&diagnosis, &build, data)
}

/// The line `text` of `source`, which must be listed once.
fn line<'a>(ledger: &'a LineUsage, source: &str, text: &str) -> &'a UsageLine {
    let found: Vec<&UsageLine> = ledger
        .lines
        .iter()
        .filter(|line| {
            line.source_id.as_deref() == Some(source) && line.text.as_deref() == Some(text)
        })
        .collect();
    assert_eq!(found.len(), 1, "{source} | {text}: {found:#?}");
    found[0]
}

#[test]
fn config_coverage_reports_reads_even_without_a_configured_value() {
    let data = data();
    let usage = ledger(
        &data,
        &[],
        &["50% increased Damage with Hits against Frozen Enemies"],
    );
    // This item waits for Frozen even when that config checkbox is absent.
    assert!(usage.referenced_variables.contains("EnemyFrozen"));
    // The rage and trigger passes query absent inputs too; there need not
    // be a stored Multiplier:TriggerChance modifier to record the query.
    assert!(usage.condition_reads.contains("CanGainRage"));
    assert!(usage.multiplier_reads.contains("TriggerChance"));
    assert!(!usage.reads.contains_key("Multiplier:TriggerChance"));
}

#[test]
fn focused_thrust_requires_spear_projectile_hits_and_configured_distance() {
    let data = data();
    // Focused Thrust (9227): 40% increased Projectile Damage with Spears
    // while no enemies are within 3 m. enemyDistance uses 10 units per metre:
    // unset/20/29.9 is inactive, 30 and 40 are active. The other 75% melee
    // line is separate and must not leak this projectile bonus into melee.
    let run = |skill: &str, weapon: &str, distance: Option<f64>, line: &str| {
        let config = distance.map_or_else(String::new, |distance| {
            format!(r#"<Input name="enemyDistance" number="{distance}"/>"#)
        });
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Huntress" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{weapon}
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config>{config}</Config></PathOfBuilding2>"#
        ))
        .unwrap();
        let options = DataOrchestratorOptions {
            mode_effective: true,
            extra_modifier_texts: [line]
                .into_iter()
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect(),
            ..Default::default()
        };
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        let usage = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        (diagnosis.session, usage)
    };
    for (amount, metres, distance) in [
        (40, 3.0, None),
        (40, 3.0, Some(20.0)),
        (40, 3.0, Some(29.9)),
        (40, 3.0, Some(30.0)),
        (40, 3.0, Some(40.0)),
        (60, 4.5, Some(40.0)),
        (60, 4.5, Some(45.0)),
    ] {
        let line = format!(
            "{amount}% increased Projectile Damage with Spears while there are no Enemies within {metres}m"
        );
        let (plain, _) = run("TwisterPlayer", "Hardwood Spear", distance, "");
        let (bonus, usage) = run("TwisterPlayer", "Hardwood Spear", distance, &line);
        let active = distance.is_some_and(|d| d >= metres * 10.0);
        let expected_hit = if active {
            run(
                "TwisterPlayer",
                "Hardwood Spear",
                distance,
                &format!("{amount}% increased Projectile Damage with Hits"),
            )
            .0
            .output()
            .total_hit_avg
        } else {
            plain.output().total_hit_avg
        };
        assert!(plain.output().total_hit_avg > 0.0);
        assert!((bonus.output().total_hit_avg - expected_hit).abs() < 1e-6);
        let damage = bonus
            .mod_db()
            .named("Damage")
            .find(|modifier| {
                modifier.tags.iter().any(|tag| {
                    matches!(
                        tag,
                        pobr_calc::ModTag::MultiplierThreshold { var, .. } if var == "enemyDistance"
                    )
                })
            })
            .unwrap();
        assert!(!damage.matches(bonus.config()));
        let hit_cfg = bonus.config().clone().with_keyword_flags(
            bonus.config().keyword_flags | pobr_data::modifier::KeywordFlags::HIT,
        );
        assert_eq!(damage.matches(&hit_cfg), active);
        let row = usage
            .lines
            .iter()
            .find(|row| row.text.as_deref() == Some(&line))
            .unwrap();
        assert_eq!(row.modifiers.len(), 1, "{row:?}");
        let modifier = &row.modifiers[0];
        assert_eq!(modifier.name, "Damage");
        if active {
            assert!(bonus.output().total_hit_avg > plain.output().total_hit_avg);
            assert_eq!(modifier.status, ModifierStatus::Applied, "{row:?}");
            assert!(modifier.read_gate.is_none());
        } else {
            assert_eq!(modifier.status, ModifierStatus::Inactive, "{row:?}");
            assert_eq!(
                modifier
                    .read_gate
                    .as_ref()
                    .unwrap()
                    .config_option
                    .as_deref(),
                Some("enemyDistance")
            );
        }
    }
    let line = "40% increased Projectile Damage with Spears while there are no Enemies within 3m";
    for (skill, weapon) in [
        ("MeleePlayer", "Hardwood Spear"),
        ("IceShotPlayer", "Heavy Bow"),
        ("FireballPlayer", "Hardwood Spear"),
    ] {
        for distance in [20.0, 40.0] {
            let (plain, _) = run(skill, weapon, Some(distance), "");
            let (bonus, usage) = run(skill, weapon, Some(distance), line);
            assert_eq!(bonus.output().total_hit_avg, plain.output().total_hit_avg);
            let row = usage
                .lines
                .iter()
                .find(|row| row.text.as_deref() == Some(line))
                .unwrap();
            assert_eq!(row.modifiers[0].status, ModifierStatus::Inactive, "{row:?}");
            assert!(row.modifiers[0].read_gate.is_none(), "{row:?}");
        }
    }
}

#[test]
fn primed_pin_and_duration_lines_have_application_readers() {
    let data = data();
    let texts = [
        "Pin Enemies which are Primed for Pinning",
        "25% increased Pin duration",
    ];
    let ledger = ledger(&data, &[], &texts);
    for text in texts {
        let row = line(&ledger, "item.amulet.explicit", text);
        assert_eq!(row.status, LineStatus::Applied, "{row:?}");
        assert_eq!(row.modifiers.len(), 1);
        assert_eq!(row.modifiers[0].status, ModifierStatus::Applied, "{row:?}");
    }
}

/// Daze duration, attack Maim and attack Blind feed the uptime views
/// (`calc::effect_views`); a curse delay line waits for a curse skill.
#[test]
fn debuff_uptime_and_curse_delay_lines_have_readers() {
    let data = data();
    let texts = [
        "25% increased Daze Duration",
        "Attacks have 25% chance to Maim on Hit",
        "10% chance to Blind Enemies on Hit with Attacks",
        "Double Activation Delay of Curses",
    ];
    let ledger = ledger(&data, &[], &texts);
    let modifier = |text| &line(&ledger, "item.amulet.explicit", text).modifiers[0];
    assert_eq!(
        modifier(texts[0]).status,
        ModifierStatus::Applied,
        "{:?}",
        modifier(texts[0])
    );
    for text in &texts[1..3] {
        // Attack-only chances on a build without an attack.
        assert_eq!(
            modifier(text).status,
            ModifierStatus::Inactive,
            "{:?}",
            modifier(text)
        );
    }
    let curse = modifier(texts[3]);
    assert_eq!(curse.status, ModifierStatus::Inactive, "{curse:?}");
    assert_eq!(
        curse.read_gate.as_ref().map(|gate| &*gate.state),
        Some("the selected skill applies a Curse")
    );
}

#[test]
fn every_line_says_what_became_of_it() {
    let data = data();
    let ledger = ledger(
        &data,
        &[
            "+100 to Armour",
            "+50 to maximum Life",
            "5% increased Experience Gain",
            "Wields a feather that sings at dawn",
        ],
        &[
            "+1 to Level of all Spell Skills",
            "Adds 5 to 10 Physical Damage to Attacks",
            "16% increased Rarity of Items found",
            "Abyssal Wasting you inflict also prevents targets from inflicting Elemental Ailments",
            "+1 to Level of all Minion Skills",
            "Minions deal 10% increased Damage",
        ],
    );

    // Applied, with the stat it reaches and its value there.
    let life = line(&ledger, "item.bodyarmour.explicit", "+50 to maximum Life");
    assert_eq!(life.status, LineStatus::Applied);
    assert!(life.used_in.contains(&"Life"), "{life:#?}");
    assert_eq!(life.holder.as_deref(), Some("Rusted Cuirass"));
    assert_eq!(life.modifiers[0].applied, Some(50.0));

    // Taken before any modifier is stored, and read by what is named.
    let armour = line(&ledger, "item.bodyarmour.explicit", "+100 to Armour");
    assert_eq!(armour.status, LineStatus::Outside);
    assert!(
        armour.reason.as_deref().unwrap().contains("own defences"),
        "{armour:#?}"
    );
    let level = line(
        &ledger,
        "item.amulet.explicit",
        "+1 to Level of all Spell Skills",
    );
    assert_eq!(level.status, LineStatus::Outside);
    let reason = level.reason.as_deref().unwrap();
    assert!(reason.contains("gem levels"), "{level:#?}");
    assert!(
        reason.ends_with("raises the level of FireballPlayer"),
        "{level:#?}"
    );
    // A gem bonus of a kind no gem of the build is raises nothing.
    let minion_level = line(
        &ledger,
        "item.amulet.explicit",
        "+1 to Level of all Minion Skills",
    );
    assert_eq!(minion_level.status, LineStatus::Unread, "{minion_level:#?}");
    // A line for minions, and no minion to give it to.
    let minions = line(
        &ledger,
        "item.amulet.explicit",
        "Minions deal 10% increased Damage",
    );
    assert_eq!(minions.status, LineStatus::Unread, "{minions:#?}");
    assert_eq!(
        minions.modifiers[0].reason.as_deref(),
        Some("the build creates no minion to give it to")
    );
    // A node's gem quality line, which a rule also recognises.
    let quality = line(&ledger, "node.20686", "+5% to [Quality] of all Skills");
    assert_eq!(quality.status, LineStatus::Outside, "{quality:#?}");

    // Read, and left out for the requirement it does not meet: a spell is
    // not an attack.
    let attack = line(
        &ledger,
        "item.amulet.explicit",
        "Adds 5 to 10 Physical Damage to Attacks",
    );
    assert_eq!(attack.status, LineStatus::Inactive);
    for modifier in &attack.modifiers {
        assert_eq!(modifier.status, ModifierStatus::Inactive);
        assert_eq!(modifier.reason.as_deref(), Some("needs Attack"));
    }

    // Item rarity is a reported multiplier (`EffectiveLootRarityMod`), so the
    // line is read; quantity is the one that changes only drops.
    let rarity = line(
        &ledger,
        "item.amulet.explicit",
        "16% increased Rarity of Items found",
    );
    assert_eq!(rarity.status, LineStatus::Applied, "{rarity:#?}");
    assert_eq!(rarity.modifiers[0].status, ModifierStatus::Applied);

    // Recognised: registered as changing nothing a calculation reports, or
    // recognised by a rule that stores nothing, which is not modelled.
    let experience = line(
        &ledger,
        "item.bodyarmour.explicit",
        "5% increased Experience Gain",
    );
    assert_eq!(experience.status, LineStatus::NoEffect);
    let unmodelled = line(
        &ledger,
        "item.amulet.explicit",
        "Abyssal Wasting you inflict also prevents targets from inflicting Elemental Ailments",
    );
    assert_eq!(unmodelled.status, LineStatus::Unmodelled);

    // No rule parses it: listed with its exact source, and among the unparsed.
    let unknown = "Wields a feather that sings at dawn";
    assert_eq!(
        line(&ledger, "item.bodyarmour.explicit", unknown).status,
        LineStatus::Unparsed
    );
    assert!(ledger.unparsed.iter().any(|line| line.text == unknown));

    // The counts are of the lines listed.
    let n = &ledger.summary;
    assert_eq!(
        n.lines,
        n.lines_applied
            + n.lines_partial
            + n.lines_inactive
            + n.lines_unread
            + n.lines_outside
            + n.lines_no_effect
            + n.lines_unmodelled
            + n.lines_unparsed
            + n.lines_no_modifier
    );
    assert_eq!(n.lines, ledger.lines.len());

    // A config option sets conditions and multipliers. One nothing in this
    // build asks for has no effect here; it is not a line left unread.
    let repeat: Vec<&UsageLine> = ledger
        .lines
        .iter()
        .filter(|line| line.source_id.as_deref() == Some("config.repeatMode"))
        .collect();
    assert!(!repeat.is_empty(), "the default repeat mode is listed");
    for line in repeat {
        assert_eq!(line.status, LineStatus::NoEffect, "{line:#?}");
        let reason = line.modifiers[0].reason.as_deref().unwrap();
        assert!(reason.contains("no calculation stage asks"), "{reason}");
    }
}

/// "Rarity of Items found" feeds the `EffectiveLootRarityMod` view, so the line
/// is applied; "Quantity of Items found" (`LootQuantity`) still changes no
/// number the calculation reports, and the ledger calls that line `no_effect`
/// rather than `unread`, so the gap queue leaves it alone.
#[test]
fn a_rarity_line_is_applied_and_a_quantity_line_has_no_calculated_effect() {
    let data = data();
    let ledger = ledger(
        &data,
        &[
            "15% increased Rarity of Items found",
            "10% increased Quantity of Items found",
        ],
        &["+10 to maximum Life"],
    );
    let rarity = line(
        &ledger,
        "item.bodyarmour.explicit",
        "15% increased Rarity of Items found",
    );
    assert_eq!(rarity.status, LineStatus::Applied, "{rarity:#?}");
    assert_eq!(rarity.modifiers[0].name, "LootRarity");
    assert_eq!(
        pobr_build::breakdown::detail::detail_kind("EffectiveLootRarityMod"),
        pobr_build::breakdown::detail::DetailKind::Sources
    );
    let quantity = line(
        &ledger,
        "item.bodyarmour.explicit",
        "10% increased Quantity of Items found",
    );
    assert_eq!(quantity.status, LineStatus::NoEffect, "{quantity:#?}");
    assert_eq!(quantity.modifiers.len(), 1, "{quantity:#?}");
    assert_eq!(quantity.modifiers[0].name, "LootQuantity");
    assert_eq!(quantity.modifiers[0].status, ModifierStatus::Unread);
    let reason = quantity.reason.as_deref().unwrap();
    assert!(
        reason.contains("item quantity changes drops, not a calculated stat"),
        "{reason}"
    );
}

#[test]
fn thresholds_recovery_and_hit_debuff_lines_reach_display_outputs() {
    let data = data();
    let lines = [
        "40% increased Elemental Ailment Threshold",
        "Gain additional Ailment Threshold equal to 17% of maximum Energy Shield",
        "Recover 2% of maximum Life on Kill",
        "Recover 3% of maximum Mana on Kill",
        "Recover 4% of maximum Energy Shield on Kill",
        "50% increased Freeze Buildup",
        "10% chance to Daze on Hit",
        "50% increased effect of Fully Broken Armour",
    ];
    let mut armour = vec!["Adds 10 to 20 Cold Damage to Spells"];
    armour.extend(lines);
    let ledger = ledger(&data, &armour, &["+2000 to maximum Energy Shield"]);
    for text in lines {
        let row = line(&ledger, "item.bodyarmour.explicit", text);
        assert_eq!(row.status, LineStatus::Applied, "{row:#?}");
    }
    for id in [
        "AilmentThreshold",
        "LifeOnKill",
        "ManaOnKill",
        "EnergyShieldOnKill",
        "FreezeBuildupPct",
        "DazeChance",
        "FullyBrokenArmourEffect",
    ] {
        assert_eq!(
            pobr_build::breakdown::detail::detail_kind(id),
            pobr_build::breakdown::detail::DetailKind::Sources,
            "{id}"
        );
    }
}

/// The named registry is exhaustively exercised with game text. The slow is
/// 50% (the game's default maximum Chill); Mail Coat reduces potency by 30%.
/// Archon passives grant 10% movement, 20% resistance and 50% reduced effect.
/// Damage and ailment readers require a damaging skill, unlike Mana Remnants.
#[test]
fn every_registered_state_reader_is_inactive_off_and_applied_on() {
    use pobr_build::calc_orchestrator::READ_UNDER_A_STATE;
    let data = data();
    for &(name, ref gate) in READ_UNDER_A_STATE {
        if name == "ElectrifiedImpales" {
            let text = "Impales inflicted with this Weapon are Electrified";
            for active in [false, true] {
                let build = parse_build(&format!(
                    r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleeDaggerPlayer" level="20" enabled="true"/>
<Gem skillId="SupportImpalePlayer" level="1" enabled="{active}"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Storm Dagger
Implicits: 1
{text}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
                ))
                .unwrap();
                let result = diagnose(&build, data, &DataOrchestratorOptions::default()).unwrap();
                let ledger = pobr_build::usage::line_usage(&result, &build, data);
                let row = line(&ledger, "item.weapon1.implicit", text);
                let damage = pobr_build::display_value(
                    result.session.output(),
                    "ElectrifiedImpaleExplosionDamagePerStack",
                );
                if active {
                    assert_eq!(row.status, LineStatus::Applied, "{row:?}");
                    assert!(damage > 0.0);
                } else {
                    assert_eq!(row.status, LineStatus::Inactive, "{row:?}");
                    assert_eq!(
                        row.modifiers[0].read_gate.as_ref().unwrap().state,
                        gate.state
                    );
                    assert_eq!(damage, 0.0);
                }
            }
            continue;
        }
        if matches!(
            name,
            pobr_calc::calc::withered::WITHERED_FIRE_HITS
                | pobr_calc::calc::withered::WITHERED_CHAOS_HITS
        ) {
            use super::withered::{
                BLACKFLAME_OLD_LINE, WITHERING_DISINTEGRATION_LINE, blackflame_build,
            };
            let line_text = if name == pobr_calc::calc::withered::WITHERED_FIRE_HITS {
                BLACKFLAME_OLD_LINE
            } else {
                WITHERING_DISINTEGRATION_LINE
            };
            let mut modern = data.clone();
            std::sync::Arc::make_mut(&mut modern.constants).poe_1_0_enemy_rules = true;
            for stacks in [0, 10] {
                let build = blackflame_build(line_text, None, true, stacks);
                let diagnosis = diagnose(
                    &build,
                    &modern,
                    &DataOrchestratorOptions {
                        mode_effective: true,
                        ..Default::default()
                    },
                )
                .unwrap();
                let usage = pobr_build::usage::line_usage(&diagnosis, &build, &modern);
                let row = line(&usage, "item.ring1.explicit", line_text);
                let modifier = &row.modifiers[0];
                assert_eq!(modifier.name, name);
                if stacks == 0 {
                    assert_eq!(modifier.status, ModifierStatus::Inactive);
                    assert_eq!(
                        modifier.read_gate.as_ref().unwrap().config_option,
                        gate.config_option
                    );
                } else {
                    assert_eq!(modifier.status, ModifierStatus::Applied);
                    assert!(usage.reads.contains_key(name));
                }
            }
            continue;
        }
        let text = match name {
            "ArmourBreakFireDamageTaken" => {
                "Fully Broken Armour you inflict also increases Fire Damage Taken from Hits"
            }
            "ArmourBreakColdDamageTaken" | "ArmourBreakLightningDamageTaken" => {
                "Fully Broken Armour you inflict also increases Cold and Lightning Damage Taken from Hits"
            }
            "FullyBrokenArmourIncreasesAllDamageFromHits" => {
                "Fully Broken Armour you inflict increases all Damage Taken from Hits instead"
            }
            "ArmourDefenseAgainstDistantHits" => {
                "Defend with 150% of Armour against Hits from Enemies that are further than 6m away"
            }
            "ArmourDefenseAgainstProjectileAttacks" => {
                "Defend with 120% of Armour against Projectile Attacks"
            }
            "ArmourDefenseAgainstCriticalHits" => {
                "Defend with 200% of Armour against Critical Hits"
            }
            "BleedFaster" | "IgniteFaster" | "PoisonFaster" => {
                "Damaging Ailments deal damage 20% faster"
            }
            "FireDamage" => "40% increased Fire Damage",
            "LightningDamage" => "40% increased Lightning Damage",
            "AilmentMagnitude" => "40% increased Magnitude of Ailments you inflict",
            "EnergyShieldRecharge" => "50% increased Energy Shield Recharge Rate",
            "EnergyShieldRechargeFaster" => "20% faster start of Energy Shield Recharge",
            "EnergyShieldRechargeBase" => "Your base Energy Shield Recharge delay is 2 seconds",
            "CurseDelay" => "Double Activation Delay of Curses",
            "CurseActivation" => "10% slower Curse Activation",
            "SelfShockEffect" => "40% reduced effect of Shock on you",
            "SelfChillEffectIsReversed" => "The Effect of Chill on you is reversed",
            "UnaffectedBySlows" => "Your speed is unaffected by Slows",
            "SlowEffectOnSelf" => "30% reduced Slowing Potency of Debuffs on You",
            "ArchonMovementSpeed" => "Archon Buffs also grant 10% increased Movement Speed",
            "ArchonElementalResistance" => {
                "Archon Buffs also grant +20% to all Elemental Resistances"
            }
            "ArchonEffect" => "50% reduced effect of Archon Buffs on you",
            "BannerElementalResistance" => {
                "Banners also grant +25% to all Elemental Resistances for affected targets"
            }
            "BannerLifeRegenPercent" => {
                "Banners also grant 4% of Life Regenerated per second to affected targets"
            }
            "AllyLifeRegenFromMaximumLife" => {
                "Allies in your Presence Regenerate Life equal to 3% of your maximum Life per second"
            }
            "AllyLifeRegenFromBaseLifeRegen" => {
                "50% of your Base Life Regeneration is granted to Allies in your Presence"
            }
            "FlaskChargeOnKillChance" => "25% Chance to gain a Charge when you kill an enemy",
            "CannotUseLifeFlasks" => "Cannot use Life Flasks",
            "NonUniqueLifeFlasksConstant" => {
                "Non-Unique Life Flasks apply their Effects constantly"
            }
            "LifeFlaskCannotBeInstant" => "Recovery from Life Flasks cannot be Instant",
            "Packleader" => "Packleader",
            "FlaskLifeRecoveryAppliesToCompanions" => {
                "Life Recovery from your Flasks also applies to your Companions"
            }
            "LifeFlaskRecoveryOnlyToPlayer" => {
                "Recovery from your Life Flasks cannot be applied to anything other than you"
            }
            "LifeFlaskAppliesToMana" => "Life flasks also recover Mana",
            "ManaFlaskAppliesToLife" => "Mana flasks also recover Life",
            "FlaskInstantRecovery" => "50% of Recovery applied Instantly",
            "LifeFlaskInstantRecovery" => "Life Recovery from Flasks is instant",
            "LifeFlaskRecoveryCanOverflow" => "Life Recovery from Flasks can Overflow Maximum Life",
            "LifeFlaskGuardOnUsePercent" => {
                "Life Flasks applied to you grant Guard for 4 seconds equal to 8% of the Life Recovery they apply"
            }
            "ManaFlaskGuardOnUsePercent" => {
                "Using a Mana Flask grants Guard equal to 100% of Flask's recovery amount for 4 seconds"
            }
            "UtilityLifeFromManaFlaskPercent" => {
                "Recover Life equal to 55% of Mana Flask's Recovery Amount when used"
            }
            "CrushingPressurePerSecond" => {
                "Gain 1 Crushing Pressure every 0.25 seconds while stationary, up to a maximum of 15"
            }
            "UtilityManaFromLifeFlaskPercent" => {
                "Recover Mana equal to 16% of Life Flask's Recovery Amount when used"
            }
            "LosePowerChargesAtMaximum" => {
                "Lose all Power Charges on reaching maximum Power Charges"
            }
            "ShockAtMaximumPowerChargesDuration" => {
                "Shocks you when you reach maximum Power Charges"
            }
            "InvocationPausesEnergy" => {
                "Invocation Skills cannot gain Energy while Triggering Spells"
            }
            "SprintHitHeavyStunBuildup" => {
                "Hits taken while Sprinting only cause 35% Heavy Stun buildup"
            }
            "SprintMovementBonus" => "Movement Speed bonus from Sprinting is halved",
            "ArmourBreakTaken" => "50% reduced Armour Break taken",
            "WitheredInfiniteDuration" => "Withered you inflict has infinite Duration",
            "WitheredPreservedByIgnite" => "Withered does not expire on Enemies Ignited by you",
            "AbyssalWastingInfiniteDuration" => "Abyssal Wasting you inflict has Infinite Duration",
            "AbyssalWastingFireResistance" => {
                "Abyssal Wasting also applies -15% to Fire Resistance"
            }
            "AbyssalWastingColdResistance" => {
                "Abyssal Wasting also applies -15% to Cold Resistance"
            }
            "AbyssalWastingLightningResistance" => {
                "Abyssal Wasting also applies -15% to Lightning Resistance"
            }
            "AbyssalWastingExplodeChance" => {
                "Abyssal Wasting you inflict also gives targets 10% chance to explode on death, dealing a tenth of their life as Physical Damage"
            }
            "AbyssalWastingPreventsCrits" => {
                "Abyssal Wasting you inflict also prevents targets from dealing Critical Hits"
            }
            "AbyssalWastingHinders" => {
                "Targets affected by Abyssal Wasting you inflict are Hindered"
            }
            "AbyssalWastingBlinds" => "Targets affected by Abyssal Wasting you inflict are Blinded",
            "AbyssalWastingDebilitates" => {
                "Targets affected by Abyssal Wasting you inflict are Debilitated"
            }
            "AbyssalWastingDoubleEnemyPower" => {
                "Targets affected by Abyssal Wasting in your Presence have double Power"
            }
            "WeaponIgniteSpreadDelay" => {
                "Ignites inflicted with this Weapon Spread to other\nEnemies that stay within 2 metres for 0.5 seconds"
            }
            "IgniteFasterAffectsSpread" => {
                "Modifiers which make Ignite deal damage faster also affect how quickly it Spreads"
            }
            "CrushingBlows" => "Your Hits are Crushing Blows",
            "MaimOnFullArmourBreak" => "Enemies you Fully Armour Break are Maimed",
            "BlindOnShock" => "Enemies you Shock are Blinded for 4 seconds",
            "MaimAfterUnpinned" => "Enemies are Maimed for 4 seconds after becoming Unpinned",
            "DisableEnemyRegenerationOnFullArmourBreak" => {
                "Enemies you Fully Armour Break cannot Regenerate Life"
            }
            "RecentlySummonedTotemsCannotDie" => {
                "Your Totems cannot die if they have been Summoned Recently"
            }
            "CompanionOnlyReviveSpeed" => {
                "Minions Revive 35% faster if all your Minions are Companions"
            }
            "CompanionUsesLifeFlaskAtLowLife" => {
                "Your Companions use your Life Flasks when reaching Low Life"
            }
            "PurifyOnKillingBlowChance" => "Purifies on Killing Blow",
            "OfferingLife" => "Offerings have 22% increased Maximum Life",
            "RecentlyCreatedOfferingsCannotBeDamaged" => {
                "Offerings cannot be damaged if they have been created Recently"
            }
            "MinionRevivalSpeed" => "Minions Revive 20% faster",
            "BuffEffect" => "Offering Skills have 30% increased Buff effect",
            "GloryGeneration" => "20% increased Glory generation",
            "GloryPerBoostedSkill" => "Skills gain 2 Glory when you use a Boosted Skill",
            "GloryPerWarcry" => "Skills generate 3 Glory when you Warcry",
            "ValourPerTenGlory" => "Gain 1 Valour per 10 Glory consumed",
            "BannerLinger" => "Banner Buffs linger on you for 2 seconds after you leave the Area",
            "BannerLifeRecoveryPercent" => "Recover 10% of maximum Life when you place a Banner",
            "BannerManaRecoveryPercent" => "Recover 10% of maximum Mana when you place a Banner",
            "BannerRemovesDamagingAilments" => {
                "Remove all Damaging Ailments on you when you place a Banner"
            }
            "BannerGloryRefundPercent" => {
                "When a Banner expires, recover 25% of the Glory required for that Banner"
            }
            "ShadeLife" => "Shades have 25% increased maximum Life",
            "ShadeDuration" => "20% increased Shade duration",
            "AdditionalShadeLimit" => "+1 to Shade Limit",
            "ImpalesOnHit" => "Hits with this Weapon Impale Frozen Enemies 2 times",
            "ImpaleEffect" => "25% increased Impale Magnitude",
            "SpectralImpales" => "• Impales inflicted are Spectral",
            "ColdCanImpale" => {
                "Treat Cold Damage as though it was Physical for determining Impale Magnitude"
            }
            "AdditionalImpalesExtracted" => "Extracts an additional Impale on Hit",
            "SurpassingAdditionalImpaleExtractionChance" => {
                "30% Surpassing chance to extract an additional Impale"
            }
            "ImpaleExplosionsInflictNeurotoxin" => {
                "• Chaos area damage dealt when Extracting Impales inflicts Neurotoxin"
            }
            "PeriodicStrikeBoostCooldown" => {
                "Strikes are Ancestrally Boosted, no more than once every 6 seconds"
            }
            "StolenKalguuranSkillNoReservation" => {
                "• Chosen Skill has 100% increased Runic Ward Cost Efficiency and no Reservation"
            }
            "ChaosCanShock" => "Chaos Damage from Hits also Contributes to Shock Chance",
            "FireCanBleed" | "ColdCanBleed" | "LightningCanBleed" => {
                "Elemental Damage also Contributes to Bleeding Magnitude"
            }
            "IgnoreNonNegativeEleRes" => {
                "Hits ignore non-negative Elemental Resistances of Frozen Enemies"
            }
            "FreezeOnOpeningBlow" => "Freezes targets with Opening Blows",
            "NightguardProtectsLifeAndES" => {
                "If you would lose Energy Shield or Life from taking Damage, Reserve that much Nightguard instead if able"
            }
            "EnemiesNearMarkedAreBlinded" => "Enemies near Enemies you Mark are Blinded",
            "IgniteSpreadDelay" => {
                "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 0.5 seconds"
            }
            "ShockCanStack" | "ShockStacksMax" => {
                "Targets can be affected by two of your Shocks at the same time"
            }
            "AlwaysIgnite" => "Hits with this Weapon always Ignite targets that are on Full Life",
            "FullArmourBreakCountsAsFullLife" => {
                "Targets you Fully Armour Break count as on Full Life"
            }
            "TotemPlacementSpeed" => "10% increased Totem Placement speed",
            "WarcrySpeed" => "10% increased Warcry Speed",
            "DaggerDamage" => "15% increased Damage with Daggers",
            "QuarterstaffDamage" => "15% increased Damage with Quarterstaves",
            "SwordDamage" => "15% increased Damage with Swords",
            "AxeDamage" => "15% increased Damage with Axes",
            "ClawDamage" => "15% increased Damage with Claws",
            "FlailDamage" => "15% increased Damage with Flails",
            "MaceDamage" => "15% increased Damage with Maces",
            "SpearDamage" => "15% increased Damage with Spears",
            "BowDamage" => "15% increased Damage with Bows",
            "CrossbowDamage" => "15% increased Damage with Crossbows",
            "UnarmedDamage" => "15% increased Unarmed Damage",
            "MeleeWeaponRangeMetre" => "+0.2 metres to Melee Strike Range with Daggers",
            "MeleeWeaponRange" => "+2 to Melee Weapon Range",
            "UnarmedRangeMetre" => "+0.2 metres to Melee Strike Range",
            "UnarmedRange" => "+2 to Melee Strike Range",
            "TerrainChainChance" => {
                "Projectiles have 50% chance to Chain an additional time from terrain"
            }
            "DetonationTime" => "20% increased Detonation Time",
            "BoostedIntimidateEffect" => {
                "30% increased effect of Intimidate inflicted by Boosted Skills"
            }
            "DodgeRollDistance" => "+0.3 metres to Dodge Roll distance",
            "OverkillDamageToNearbyPercent" => {
                "Deal 30% of Overkill damage to enemies within 2 metres of the enemy killed"
            }
            "DecayTransferOnKillPercent" => {
                "Enemies you Kill inflict 20% of their Decay on another enemy within 3 metres"
            }
            "ManaRegenAppliesToEnergyShieldRecharge" => {
                "Increases and Reductions to Mana Regeneration Rate also apply to Energy Shield Recharge Rate"
            }
            "ManaRegenAppliesToManaFlaskRecovery" => {
                "Increases and Reductions to Mana Regeneration Rate also apply to amount of Mana Recovered by Flasks"
            }
            "FlasksDoNotRecoverLife" => "Flasks do not Recover Life",
            "LifeFlaskEffectNotRemoved" => "Effect is not removed when Unreserved Life is Filled",
            "BowAttackLifeFlaskConsumePercent" | "BowAttackLifeFlaskAddedPhysPercent" => {
                "Bow Attacks consume 20% of your maximum Life Flask Charges if possible to deal added Physical damage equal to 5% of Flask's Life Recovery amount"
            }
            "CritCannotExtractImpale" => "Critical Hits cannot Extract Impale",
            "UseFacebreakerItemDamage" => {
                "Unarmed Attacks that would use an Equipped One Hand Mace's damage use this Item's damage"
            }
            "FacebreakerPhysicalMin" | "FacebreakerPhysicalMax" => {
                "Has 8 to 12 Physical damage, +3 to +4 per Boss's Face Broken"
            }
            "FacebreakerFireMin" | "FacebreakerFireMax" => {
                "Has 9 to 14 Fire damage, +3 to +5 per Boss's Face Broken"
            }
            "RallyWeaponDamage" => "Rallies for 10% of Weapon Damage",
            "ArchonCriticalDamageBonus" => {
                "Archon Buffs also grant 30% increased Critical Damage Bonus"
            }
            "MinionDamageFromPlayerRage" => "Every Rage also grants you 1% increased Minion Damage",
            "MinionAttackSpeedFromPlayerRage" => {
                "Every five Rage also grants you 2% increased Minion Attack Speed"
            }
            "MinionResistancesEqualYours" => "Minions' Resistances are equal to yours",
            "WitheredReducedEnemyDamage" => {
                "Withered also causes enemies to deal 1% reduced Damage"
            }
            "CorruptedBloodAdditionalLifeLoss" => {
                "20% reduced additional Life Loss from Corrupted Blood"
            }
            "DeflectedCriticalDeflectEffect" => {
                "Prevent +15% of Damage from Deflected Critical Hits"
            }
            "TotemActionSpeedCannotBeBelowBase" => {
                "Totems' Action Speed cannot be modified to below base value"
            }
            _ => panic!("new registered reader {name} needs an off/on fixture"),
        };
        for active in [false, true] {
            let weapon_damage_base = match name {
                "DaggerDamage" | "MeleeWeaponRangeMetre" | "MeleeWeaponRange" => {
                    Some("Ethereal Blade")
                }
                "QuarterstaffDamage" => Some("Wrapped Quarterstaff"),
                "SwordDamage" => Some("Shortsword"),
                "AxeDamage" => Some("Dull Hatchet"),
                "ClawDamage" => Some("Crude Claw"),
                "FlailDamage" => Some("Splintered Flail"),
                "MaceDamage" => Some("Wooden Club"),
                "SpearDamage" => Some("Hardwood Spear"),
                "BowDamage" => Some("Crude Bow"),
                "CrossbowDamage" => Some("Makeshift Crossbow"),
                _ => None,
            };
            let weapon_reader = matches!(
                name,
                "WeaponIgniteSpreadDelay"
                    | "IgniteFasterAffectsSpread"
                    | "PurifyOnKillingBlowChance"
                    | "ImpalesOnHit"
                    | "AdditionalImpalesExtracted"
                    | "FreezeOnOpeningBlow"
                    | "AlwaysIgnite"
            );
            let damage_reader = matches!(
                name,
                "FireDamage"
                    | "LightningDamage"
                    | "AilmentMagnitude"
                    | "BleedFaster"
                    | "IgniteFaster"
                    | "PoisonFaster"
                    | "CrushingBlows"
                    | "ChaosCanShock"
                    | "FireCanBleed"
                    | "ColdCanBleed"
                    | "LightningCanBleed"
                    | "IgnoreNonNegativeEleRes"
                    | "UnarmedDamage"
                    | "UnarmedRangeMetre"
                    | "UnarmedRange"
                    | "TerrainChainChance"
                    | "IgniteSpreadDelay"
            );
            let glory_reader = matches!(
                name,
                "GloryGeneration"
                    | "GloryPerBoostedSkill"
                    | "GloryPerWarcry"
                    | "ValourPerTenGlory"
                    | "BannerLinger"
                    | "BannerLifeRecoveryPercent"
                    | "BannerManaRecoveryPercent"
                    | "BannerRemovesDamagingAilments"
                    | "BannerGloryRefundPercent"
            );
            let shade_reader =
                matches!(name, "ShadeLife" | "ShadeDuration" | "AdditionalShadeLimit");
            let impale_inflict_reader =
                matches!(name, "ImpaleEffect" | "SpectralImpales" | "ColdCanImpale");
            let impale_extract_reader = matches!(
                name,
                "AdditionalImpalesExtracted"
                    | "SurpassingAdditionalImpaleExtractionChance"
                    | "CritCannotExtractImpale"
            );
            let skill = if (damage_reader
                || (weapon_reader && !impale_extract_reader)
                || weapon_damage_base.is_some())
                && !active
            {
                "ManaRemnantsPlayer"
            } else if matches!(
                name,
                "OverkillDamageToNearbyPercent" | "DecayTransferOnKillPercent"
            ) && !active
            {
                "ShockwaveTotemPlayer"
            } else if name == "BowDamage" && active {
                "IceShotPlayer"
            } else if name == "CrossbowDamage" && active {
                "PermafrostBoltsPlayer"
            } else if impale_inflict_reader || impale_extract_reader {
                "MeleeDaggerPlayer"
            } else if weapon_reader
                || (name == "PeriodicStrikeBoostCooldown" && active)
                || ((weapon_damage_base.is_some()
                    || matches!(
                        name,
                        "UnarmedDamage"
                            | "UnarmedRangeMetre"
                            | "UnarmedRange"
                            | "UseFacebreakerItemDamage"
                            | "FacebreakerPhysicalMin"
                            | "FacebreakerPhysicalMax"
                            | "FacebreakerFireMin"
                            | "FacebreakerFireMax"
                    ))
                    && active)
            {
                "MeleePlayer"
            } else if matches!(
                name,
                "RecentlySummonedTotemsCannotDie"
                    | "TotemPlacementSpeed"
                    | "TotemActionSpeedCannotBeBelowBase"
            ) && (active || name == "RecentlySummonedTotemsCannotDie")
            {
                "ShockwaveTotemPlayer"
            } else if name == "WarcrySpeed" && active {
                "InfernalCryPlayer"
            } else if name == "DetonationTime" && active {
                "OilGrenadePlayer"
            } else if matches!(
                name,
                "OfferingLife" | "RecentlyCreatedOfferingsCannotBeDamaged"
            ) && (active || name == "RecentlyCreatedOfferingsCannotBeDamaged")
            {
                "BoneOfferingPlayer"
            } else if glory_reader && active {
                "WarBannerPlayer"
            } else if shade_reader && active {
                "ShroudPlayer"
            } else if matches!(
                name,
                "LightningDamage" | "ArmourBreakLightningDamageTaken" | "LightningCanBleed"
            ) {
                "ArcPlayer"
            } else if matches!(name, "ArmourBreakColdDamageTaken" | "ColdCanBleed") {
                "IceNovaPlayer"
            } else if name == "CrushingPressurePerSecond" {
                "TriggeredMountainsWakePlayer"
            } else if active && matches!(name, "CurseDelay" | "CurseActivation") {
                "DespairPlayer"
            } else {
                "FireballPlayer"
            };
            let charm = matches!(
                name,
                "UtilityLifeFromManaFlaskPercent" | "UtilityManaFromLifeFlaskPercent"
            );
            let is_local_flask_reader =
                charm || matches!(name, "FlaskChargeOnKillChance" | "FlaskInstantRecovery");
            let is_flask_flag = matches!(
                name,
                "CannotUseLifeFlasks"
                    | "NonUniqueLifeFlasksConstant"
                    | "LifeFlaskCannotBeInstant"
                    | "FlaskLifeRecoveryAppliesToCompanions"
                    | "LifeFlaskRecoveryOnlyToPlayer"
                    | "LifeFlaskAppliesToMana"
                    | "ManaFlaskAppliesToLife"
                    | "LifeFlaskInstantRecovery"
                    | "LifeFlaskRecoveryCanOverflow"
                    | "LifeFlaskGuardOnUsePercent"
                    | "ManaFlaskGuardOnUsePercent"
                    | "CompanionUsesLifeFlaskAtLowLife"
                    | "ManaRegenAppliesToManaFlaskRecovery"
                    | "FlasksDoNotRecoverLife"
                    | "LifeFlaskEffectNotRemoved"
                    | "BowAttackLifeFlaskConsumePercent"
                    | "BowAttackLifeFlaskAddedPhysPercent"
            );
            let flask = if is_flask_flag && active {
                let base = if matches!(
                    name,
                    "ManaFlaskAppliesToLife"
                        | "ManaFlaskGuardOnUsePercent"
                        | "ManaRegenAppliesToManaFlaskRecovery"
                ) {
                    "Ultimate Mana Flask"
                } else {
                    "Ultimate Life Flask"
                };
                format!(
                    r#"<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{base}
Implicits: 0
</Item><ItemSet id="1"><Slot name="Flask 1" itemId="1" active="false"/></ItemSet></Items>"#
                )
            } else {
                String::new()
            };
            let config = gate
                .config_option
                .as_deref()
                .map(|option| {
                    if option == "enemyDamageType" {
                        format!(r#"<Config><Input name="enemyDamageType" string="{}"/></Config>"#,
                            if active { "Projectile" } else { "Melee" })
                    } else if option == "enemyDistance" {
                        let distance = if active { 61 } else { 60 };
                        format!(r#"<Config><Input name="enemyDistance" number="{distance}"/></Config>"#)
                    } else if option == "enemyCritChance" {
                        let chance = if active { 100 } else { 0 };
                        format!(r#"<Config><Input name="enemyCritChance" number="{chance}"/></Config>"#)
                    } else if option == "mountainsWakeMovingPercent" {
                        if active {
                            r#"<Config><Input name="mountainsWakeMovingPercent" number="50"/></Config>"#.to_string()
                        } else {
                            String::new()
                        }
                    } else if option == "enemyKillsPerSecond" {
                        // Count-type kill rate: absent when off, 2/s when on.
                        if active {
                            r#"<Config><Input name="enemyKillsPerSecond" number="2"/></Config>"#.to_string()
                        } else {
                            String::new()
                        }
                    } else if option == "powerChargeMaximumElapsedSeconds" {
                        // Float elapsed seconds: absent when off, 0s when on.
                        if active {
                            r#"<Config><Input name="powerChargeMaximumElapsedSeconds" number="0"/></Config>"#.to_string()
                        } else {
                            String::new()
                        }
                    } else if option == "incomingArmourBreak" {
                        if active {
                            r#"<Config><Input name="incomingArmourBreak" number="200"/></Config>"#.to_string()
                        } else {
                            String::new()
                        }
                    } else if option == "availableNightguard" {
                        if active {
                            r#"<Config><Input name="availableNightguard" number="200"/></Config>"#.to_string()
                        } else {
                            String::new()
                        }
                    } else if option == "selfCorruptedBloodStored" {
                        if active {
                            r#"<Config><Input name="selfCorruptedBloodStored" number="100"/></Config>"#.to_string()
                        } else {
                            String::new()
                        }
                    } else if option == "timeSinceEnemyArmourBreak" {
                        if active {
                            r#"<Config><Input name="conditionEnemyArmourBroken" boolean="true"/><Input name="timeSinceEnemyArmourBreak" number="1"/></Config>"#.to_string()
                        } else {
                            r#"<Config><Input name="conditionEnemyArmourBroken" boolean="true"/></Config>"#.to_string()
                        }
                    } else if option == "timeSinceAbyssalWasting" {
                        if active {
                            let presence = if name == "AbyssalWastingDoubleEnemyPower" {
                                r#"<Input name="conditionEnemyInPresence" boolean="true"/>"#
                            } else {
                                ""
                            };
                            format!(
                                r#"<Config><Input name="timeSinceAbyssalWasting" number="2"/>{presence}</Config>"#
                            )
                        } else {
                            String::new()
                        }
                    } else if option == "multiplierMinionsInPresence" {
                        String::new()
                    } else if option == "multiplierWitheredStackCount" {
                        let count = if active { 5 } else { 0 };
                        format!(
                            r#"<Config><Input name="multiplierWitheredStackCount" number="{count}"/></Config>"#
                        )
                    } else if option == "multiplierImpalesOnEnemy" {
                        let count = if active { 5 } else { 0 };
                        format!(
                            r#"<Config><Input name="multiplierImpalesOnEnemy" number="{count}"/></Config>"#
                        )
                    } else {
                        // An explicit 50% Chill with 40% reduced effect slows
                        // actions by 30%; the state alone supplies no magnitude.
                        let magnitude = if option == "conditionChilled" {
                            r#"<Input name="conditionChilledEffect" number="50"/>"#
                        } else {
                            ""
                        };
                        format!(
                            r#"<Config><Input name="{option}" boolean="{active}"/>{magnitude}</Config>"#
                        )
                    }
                })
                .unwrap_or_default();
            let config = if config.is_empty() && active {
                match name {
                    "FreezeOnOpeningBlow" | "AlwaysIgnite" => {
                        r#"<Config><Input name="conditionEnemyFullLife" boolean="true"/></Config>"#
                            .to_string()
                    }
                    "IgnoreNonNegativeEleRes" => {
                        r#"<Config><Input name="conditionEnemyFrozen" boolean="true"/></Config>"#
                            .to_string()
                    }
                    _ => config,
                }
            } else {
                config
            };
            let config = if config.is_empty()
                && matches!(
                    name,
                    "MinionDamageFromPlayerRage" | "MinionAttackSpeedFromPlayerRage"
                ) {
                r#"<Config><Input name="multiplierRage" number="10"/></Config>"#.to_string()
            } else {
                config
            };
            let extra_skill = if matches!(
                name,
                "BannerElementalResistance" | "BannerLifeRegenPercent"
            ) {
                r#"<Skill enabled="true"><Gem skillId="WarBannerReservationPlayer" level="20"/></Skill>"#
            } else if name == "MinionRevivalSpeed" && active {
                r#"<Skill enabled="true"><Gem skillId="SummonSkeletalWarriorsPlayer" level="20"/></Skill>"#
            } else if name == "BuffEffect" && active {
                r#"<Skill enabled="true"><Gem skillId="PainOfferingPlayer" level="20"/></Skill>"#
            } else if name == "StolenKalguuranSkillNoReservation" && active {
                r#"<Skill enabled="true"><Gem skillId="AscendancyMetaRemnantsOfKalguurPlayer" level="20" enabled="true"/></Skill>"#
            } else if name.starts_with("AllyLifeRegenFrom")
                || name == "RallyWeaponDamage"
                || (matches!(
                    name,
                    "Packleader"
                        | "CompanionOnlyReviveSpeed"
                        | "MinionDamageFromPlayerRage"
                        | "MinionAttackSpeedFromPlayerRage"
                        | "MinionResistancesEqualYours"
                ) && active)
                || matches!(
                    name,
                    "FlaskLifeRecoveryAppliesToCompanions"
                        | "LifeFlaskRecoveryOnlyToPlayer"
                        | "CompanionUsesLifeFlaskAtLowLife"
                )
            {
                r#"<Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19"/></Skill>"#
            } else {
                ""
            };
            let support_gem = if impale_inflict_reader && active {
                r#"<Gem skillId="SupportImpalePlayer" level="1" enabled="true"/>"#
            } else {
                ""
            };
            let mut build = if weapon_reader {
                let extra_line = if name == "IgniteFasterAffectsSpread" {
                    "Ignites inflicted with this Weapon Spread to other\nEnemies that stay within 2 metres for 0.5 seconds\n"
                } else {
                    ""
                };
                let extra_cfg = if name == "ImpalesOnHit" && active {
                    r#"<Config><Input name="conditionEnemyFrozen" boolean="true"/></Config>"#
                } else {
                    ""
                };
                let weapon_base = if name == "AdditionalImpalesExtracted" {
                    "Glass Shank"
                } else {
                    "Shortsword"
                };
                parse_build(&format!(
                    r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Weapon
{weapon_base}
Implicits: 0
{extra_line}{text}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
{config}{extra_cfg}</PathOfBuilding2>"#
                ))
                .unwrap()
            } else if charm {
                let base = if name == "UtilityLifeFromManaFlaskPercent" {
                    "Ultimate Mana Flask"
                } else {
                    "Ultimate Life Flask"
                };
                let flask_id = if active { 2 } else { 0 };
                parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Arakaali's Gift
Antidote Charm
Implicits: 0
{text}
</Item><Item id="2">Rarity: NORMAL
{base}
Implicits: 0
</Item><ItemSet id="1"><Slot name="Charm 1" itemId="1"/><Slot name="Flask 1" itemId="{flask_id}"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap()
            } else if is_local_flask_reader {
                parse_build(&format!(
                    r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: MAGIC
Undiluted Ultimate Life Flask
Implicits: 0
{text}
</Item><ItemSet id="1"><Slot name="Flask 1" itemId="1" active="true"/></ItemSet></Items>
{config}</PathOfBuilding2>"#
                ))
                .unwrap()
            } else if name == "InvocationPausesEnergy" && active {
                parse_build(
                    r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="2">
<Gem skillId="MetaElementalInvocationPlayer" level="20" enabled="true"/>
<Gem skillId="FireballPlayer" level="20" enabled="true"/>
</Skill></Skills>
</PathOfBuilding2>"#,
                )
                .unwrap()
            } else if impale_inflict_reader || impale_extract_reader {
                parse_build(&format!(
                    r#"<PathOfBuilding2>
<Build level="80" className="Monk" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/>{support_gem}</Skill>{extra_skill}</Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Glass Shank
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
{config}{flask}</PathOfBuilding2>"#
                ))
                .unwrap()
            } else if name == "DodgeRollDistance" && active {
                parse_build(
                    r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true" mainActiveSkill="2">
<Gem skillId="MetaCastOnDodgePlayer" level="20" enabled="true"/>
<Gem skillId="FireballPlayer" level="20" enabled="true"/>
</Skill></Skills>
</PathOfBuilding2>"#,
                )
                .unwrap()
            } else if name == "RallyWeaponDamage" {
                parse_build(&format!(
                    r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill>{extra_skill}</Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Shortsword
Implicits: 1
{text}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
{config}</PathOfBuilding2>"#
                ))
                .unwrap()
            } else if let Some(base) = weapon_damage_base
                && active
            {
                parse_build(&format!(
                    r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{base}
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
{config}</PathOfBuilding2>"#
                ))
                .unwrap()
            } else {
                parse_build(&format!(
                    r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/>{support_gem}</Skill>{extra_skill}</Skills>
{config}{flask}</PathOfBuilding2>"#
                ))
                .unwrap()
            };
            if name.starts_with("AllyLifeRegenFrom") || name == "RallyWeaponDamage" {
                build
                    .config
                    .multipliers
                    .insert("MinionPresenceCount".into(), f64::from(u8::from(active)));
            }
            let mut options = DataOrchestratorOptions {
                mode_effective: name.starts_with("ArmourBreak")
                    || name.starts_with("ArmourDefenseAgainst")
                    || name.starts_with("AbyssalWasting")
                    || matches!(
                        name,
                        "WitheredInfiniteDuration"
                            | "WitheredPreservedByIgnite"
                            | "WitheredReducedEnemyDamage"
                            | "WeaponIgniteSpreadDelay"
                            | "IgniteSpreadDelay"
                            | "IgniteFasterAffectsSpread"
                            | "MaimOnFullArmourBreak"
                            | "BlindOnShock"
                            | "MaimAfterUnpinned"
                            | "DisableEnemyRegenerationOnFullArmourBreak"
                            | "PurifyOnKillingBlowChance"
                            | "ImpaleExplosionsInflictNeurotoxin"
                            | "IgnoreNonNegativeEleRes"
                            | "EnemiesNearMarkedAreBlinded"
                            | "ShockCanStack"
                            | "ShockStacksMax"
                            | "FullArmourBreakCountsAsFullLife"
                            | "FullyBrokenArmourIncreasesAllDamageFromHits"
                            | "OverkillDamageToNearbyPercent"
                            | "DecayTransferOnKillPercent"
                    ),
                extra_modifier_texts: if is_local_flask_reader
                    || weapon_reader
                    || name == "RallyWeaponDamage"
                {
                    Vec::new()
                } else {
                    vec![text.to_string()]
                },
                ..Default::default()
            };
            if matches!(
                name,
                "WitheredInfiniteDuration"
                    | "WitheredPreservedByIgnite"
                    | "WitheredReducedEnemyDamage"
            ) && (active || name == "WitheredPreservedByIgnite")
            {
                options
                    .extra_modifier_texts
                    .push("25% chance to inflict Withered for 2 seconds on Hit".into());
            }
            if active && name.starts_with("AbyssalWasting") {
                options
                    .extra_modifier_texts
                    .push("Inflict Abyssal Wasting on Hit".into());
            }
            if active
                && matches!(
                    name,
                    "WeaponIgniteSpreadDelay" | "IgniteFasterAffectsSpread" | "AlwaysIgnite"
                )
            {
                options.extra_modifier_texts.extend([
                    "Adds 100 to 100 Fire Damage to Attacks".into(),
                    "100% chance to Ignite on Hit".into(),
                ]);
            }
            if active && name == "IgniteSpreadDelay" {
                options
                    .extra_modifier_texts
                    .push("100% chance to Ignite on Hit".into());
            }
            if active && name == "ChaosCanShock" {
                options
                    .extra_modifier_texts
                    .push("Adds 100 to 100 Chaos Damage to Spells".into());
            }
            if matches!(
                name,
                "MinionDamageFromPlayerRage" | "MinionAttackSpeedFromPlayerRage"
            ) {
                options
                    .extra_modifier_texts
                    .push("Gain 2 Rage on Melee Hit".into());
            }
            if active && name == "NightguardProtectsLifeAndES" {
                options
                    .extra_modifier_texts
                    .push("Base Maximum Nightguard is 100".into());
            }
            if active && name == "BoostedIntimidateEffect" {
                build.config.conditions.insert("Boosted".into(), true);
                options
                    .extra_modifier_texts
                    .push("Boosted Skills have a 50% chance to Intimidate on hit".into());
            }
            if name == "FlaskInstantRecovery" && !active {
                options
                    .extra_modifier_texts
                    .push("Recovery from Life Flasks cannot be Instant".into());
            }
            if name == "LifeFlaskRecoveryOnlyToPlayer" {
                options
                    .extra_modifier_texts
                    .push("Life Recovery from your Flasks also applies to your Companions".into());
            }
            if active && matches!(name, "UnaffectedBySlows" | "SlowEffectOnSelf") {
                options
                    .extra_modifier_texts
                    .push("50% reduced Action Speed".to_string());
            }
            if active
                && matches!(
                    name,
                    "EnergyShieldRecharge"
                        | "EnergyShieldRechargeFaster"
                        | "EnergyShieldRechargeBase"
                        | "ManaRegenAppliesToEnergyShieldRecharge"
                )
            {
                options
                    .extra_modifier_texts
                    .push("+100 to maximum Energy Shield".into());
            }
            if active
                && matches!(
                    name,
                    "FacebreakerPhysicalMin"
                        | "FacebreakerPhysicalMax"
                        | "FacebreakerFireMin"
                        | "FacebreakerFireMax"
                )
            {
                options.extra_modifier_texts.push(
                    "Unarmed Attacks that would use an Equipped One Hand Mace's damage use this Item's damage"
                        .into(),
                );
            }
            if active && matches!(name, "BleedFaster" | "PoisonFaster") {
                options.extra_modifier_texts.extend([
                    "Adds 100 to 100 Physical Damage to Spells".into(),
                    "100% chance to Bleed on Hit".into(),
                    "100% chance to Poison on Hit".into(),
                ]);
            }
            let diagnosis = diagnose(&build, &data, &options).unwrap();
            let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
            let modifier = ledger
                .lines
                .iter()
                .flat_map(|line| &line.modifiers)
                .find(|modifier| {
                    if is_local_flask_reader {
                        modifier.name.ends_with(&format!(":{name}"))
                    } else {
                        modifier.name == name
                    }
                })
                .unwrap();
            assert_eq!(
                modifier.status,
                if active {
                    ModifierStatus::Applied
                } else {
                    ModifierStatus::Inactive
                },
                "{name} active={active}: {modifier:?}"
            );
            assert_eq!(modifier.read_gate.is_some(), !active, "{name}");
            if active {
                assert!(
                    if is_local_flask_reader {
                        ledger
                            .reads
                            .keys()
                            .any(|key| key.ends_with(&format!(":{name}")))
                    } else {
                        ledger.reads.contains_key(name)
                    },
                    "{name}: reader must actually run"
                );
            } else {
                assert!(!diagnosis.unread_modifiers.iter().any(|modifier| {
                    if is_local_flask_reader {
                        modifier.name.ends_with(&format!(":{name}"))
                    } else {
                        modifier.name == name
                    }
                }));
                assert!(modifier.reason.as_deref().unwrap().contains(&*gate.state));
            }
        }
    }
}

#[test]
fn curse_on_self_count_gates_per_curse_damage() {
    // Game stat damage_+%_per_active_curse_on_self (Warding Fetish passive
    // 31925): 30% per curse, so 2 curses is 60% increased Damage.
    let data = data();
    let text = "30% increased Damage per Curse on you";
    for curses in [None, Some(2.0)] {
        let config = curses
            .map(|n| {
                format!(r#"<Config><Input name="multiplierCursesOnSelf" number="{n}"/></Config>"#)
            })
            .unwrap_or_default();
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
{config}</PathOfBuilding2>"#
        ))
        .unwrap();
        let diagnosis = diagnose(
            &build,
            &data,
            &DataOrchestratorOptions {
                extra_modifier_texts: vec![text.to_string()],
                ..Default::default()
            },
        )
        .unwrap();
        let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        let row = ledger
            .lines
            .iter()
            .find(|row| row.text.as_deref() == Some(text))
            .unwrap();
        let modifier = &row.modifiers[0];
        assert_eq!(modifier.name, "Damage", "{row:?}");
        match curses {
            None => {
                assert_eq!(modifier.status, ModifierStatus::Inactive, "{row:?}");
                assert_eq!(
                    modifier.reason.as_deref(),
                    Some("scaled to 0: Multiplier CurseOnSelf is 0"),
                    "{row:?}"
                );
                assert_eq!(
                    modifier
                        .read_gate
                        .as_ref()
                        .map(|gate| gate.config_option.as_deref()),
                    Some(Some("multiplierCursesOnSelf")),
                    "{modifier:?}"
                );
                let gate = modifier.read_gate.as_ref().unwrap();
                std::assert_matches!(gate.state, std::borrow::Cow::Owned(_));
                std::assert_matches!(gate.config_option, Some(std::borrow::Cow::Owned(_)));
                assert_eq!(
                    serde_json::to_value(gate).unwrap(),
                    serde_json::json!({
                        "state": "CurseOnSelf is 0",
                        "config_option": "multiplierCursesOnSelf"
                    })
                );
            }
            Some(_) => {
                assert_eq!(modifier.status, ModifierStatus::Applied, "{row:?}");
                assert_eq!(modifier.applied, Some(60.0), "{row:?}");
            }
        }
    }
}

#[test]
fn config_setters_include_conditions_already_known_to_the_engine() {
    let data = data();
    let text = "20% faster start of Energy Shield Recharge while affected by an Archon Buff";
    let ledger = ledger(&data, &["+200 to maximum Energy Shield"], &[text]);
    let row = line(&ledger, "item.amulet.explicit", text);
    assert_eq!(row.status, LineStatus::Inactive, "{row:?}");
    assert_eq!(
        row.modifiers[0].reason.as_deref(),
        Some("Condition AffectedByArchon not met")
    );
    assert_eq!(
        ledger
            .condition_configs
            .get("AffectedByArchon")
            .map(String::as_str),
        Some("conditionAffectedByArchon")
    );
    assert!(
        !ledger
            .conditions
            .iter()
            .any(|entry| entry.condition == "AffectedByArchon")
    );
}

#[test]
fn hit_requirements_report_the_unmet_enemy_condition() {
    let data = data();
    // Thin Ice: damage_+%_vs_frozen_enemies gives 50% increased hit damage.
    // Both the spell and the crossbow hit; Frozen is the missing requirement.
    let text = "50% increased Damage with Hits against Frozen Enemies";
    for skill in ["FrostboltPlayer", "MeleeCrossbowPlayer"] {
        let mut unfrozen_hit = 0.0;
        for frozen in [false, true] {
            let build = parse_build(&format!(
                r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="{skill}" level="20" enabled="true"/></Skill></Skills>
<Items><Item id="1">Rarity: NORMAL
Makeshift Crossbow
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
<Config><Input name="conditionEnemyFrozen" boolean="{frozen}"/></Config>
</PathOfBuilding2>"#
            ))
            .unwrap();
            let diagnosis = diagnose(
                &build,
                &data,
                &DataOrchestratorOptions {
                    mode_effective: true,
                    extra_modifier_texts: vec![text.to_string()],
                    ..Default::default()
                },
            )
            .unwrap();
            let hit = diagnosis.session.output().total_hit_avg;
            assert!(hit > 0.0, "{skill} produces hits");
            let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
            let row = ledger
                .lines
                .iter()
                .find(|row| row.text.as_deref() == Some(text))
                .unwrap();
            let modifier = &row.modifiers[0];
            if frozen {
                assert_eq!(modifier.status, ModifierStatus::Applied, "{row:?}");
                assert!(modifier.reason.is_none());
                assert!((hit - unfrozen_hit * 1.5).abs() < 1e-6);
            } else {
                unfrozen_hit = hit;
                assert_eq!(modifier.status, ModifierStatus::Inactive, "{row:?}");
                assert_eq!(
                    modifier.reason.as_deref(),
                    Some("Condition EnemyFrozen not met")
                );
                assert_eq!(
                    ledger
                        .condition_configs
                        .get("EnemyFrozen")
                        .map(String::as_str),
                    Some("conditionEnemyFrozen")
                );
            }
        }
    }
}

#[test]
fn build_and_calc_pass_conditions_are_declared_even_when_not_met() {
    let data = data();
    // Crystallised Immunities grants 100% avoidance for the majority colour;
    // this Fireball build has no supports, so none of its three states holds.
    let lines = [
        "Immune to Ignite if a majority of your Socketed Support Gems are Red",
        "Immune to Shock if a majority of your Socketed Support Gems are Green",
        "Immune to Chill if a majority of your Socketed Support Gems are Blue",
        "10% increased Damage while wielding a Bow",
        "Critical Hits deal 10% increased Damage",
        "40% increased Fire Damage while affected by Herald of Ash",
        "40% increased Lightning Damage while affected by Herald of Thunder",
    ];
    let ledger = ledger(&data, &["Adds 1 to 1 Lightning Damage to Spells"], &lines);
    for (text, condition) in lines.iter().zip([
        "MajorityRedSocketedSupports",
        "MajorityGreenSocketedSupports",
        "MajorityBlueSocketedSupports",
        "UsingBow",
        "CriticalStrike",
        "AffectedByHeraldofAsh",
        "AffectedByHeraldofThunder",
    ]) {
        let row = line(&ledger, "item.amulet.explicit", text);
        assert!(
            ledger.condition_states.contains(condition),
            "{condition}: {row:?}"
        );
        assert!(
            !ledger
                .conditions
                .iter()
                .any(|entry| entry.condition == condition)
        );
        if condition != "CriticalStrike" {
            assert_eq!(row.status, LineStatus::Inactive, "{row:?}");
            assert_eq!(
                row.modifiers[0].reason,
                Some(format!("Condition {condition} not met"))
            );
        }
    }
    assert!(!ledger.condition_states.contains("NothingSetsThis"));
}

#[test]
fn equipped_defence_lines_require_the_corresponding_offhand() {
    let data = data();
    let focus = "75% increased Energy Shield from Equipped Focus";
    let shield = "100% increased Armour, Evasion and Energy Shield from Equipped Shield";
    for (base, active_text, inactive_text, condition) in [
        ("Woven Focus", focus, shield, "UsingShield"),
        ("Splintered Tower Shield", shield, focus, "UsingFocus"),
    ] {
        // Every defence is nonzero to exercise every member of the Shield line.
        let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Offhand
{base}
Implicits: 0
+20 to Armour
+20 to Evasion Rating
+50 to maximum Energy Shield
</Item><ItemSet id="1"><Slot name="Weapon 2" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap();
        let options = DataOrchestratorOptions {
            extra_modifier_texts: vec![focus.into(), shield.into()],
            ..Default::default()
        };
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        for (text, status) in [
            (active_text, LineStatus::Applied),
            (inactive_text, LineStatus::Inactive),
        ] {
            let row = ledger
                .lines
                .iter()
                .find(|line| line.text.as_deref() == Some(text))
                .unwrap();
            assert_eq!(row.status, status, "{row:?}");
            if status == LineStatus::Inactive {
                for modifier in &row.modifiers {
                    assert_eq!(
                        modifier.reason.as_deref(),
                        Some(format!("Condition {condition} not met").as_str())
                    );
                }
            }
        }
        assert!(ledger.condition_states.contains(condition));
    }

    // A Buckler is an Evasion Shield and also satisfies `Condition:UsingShield`.
    let buckler_build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Huntress" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Buckler
Leather Buckler
Implicits: 0
+20 to Evasion Rating
</Item><ItemSet id="1"><Slot name="Weapon 2" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![focus.into(), shield.into()],
        ..Default::default()
    };
    let diagnosis = diagnose(&buckler_build, &data, &options).unwrap();
    let ledger = pobr_build::usage::line_usage(&diagnosis, &buckler_build, &data);
    assert!(ledger.condition_states.contains("UsingShield"));
    let shield_row = ledger
        .lines
        .iter()
        .find(|line| line.text.as_deref() == Some(shield))
        .unwrap();
    assert_eq!(shield_row.status, LineStatus::Partial, "{shield_row:?}");
    assert_eq!(shield_row.used_in, vec!["Evasion"]);
    let focus_row = ledger
        .lines
        .iter()
        .find(|line| line.text.as_deref() == Some(focus))
        .unwrap();
    assert_eq!(focus_row.status, LineStatus::Inactive, "{focus_row:?}");
}

#[test]
fn split_shield_item_classes_satisfy_using_shield_and_shield_defence_lines() {
    use pobr_data::catalog::{ArmourBaseStats, BaseItemDef};

    let mut data = data().clone();
    let shield_line = "100% increased Armour, Evasion and Energy Shield from Equipped Shield";
    let classes = [
        ("TestShield", "Shield", true),
        ("TestShieldPlural", "Shields", true),
        ("TestTowerShield", "Tower Shield", true),
        ("TestTowerShieldPlural", "Tower Shields", true),
        ("TestCrestShield", "Crest Shield", true),
        ("TestCrestShieldPlural", "Crest Shields", true),
        ("TestTarge", "Targe", true),
        ("TestTargePlural", "Targes", true),
        ("TestBuckler", "Buckler", true),
        ("TestBucklerPlural", "Bucklers", true),
        ("TestFocus", "Focus", false),
    ];
    for (name, item_class, _) in classes {
        data.base_items.insert(
            name.into(),
            BaseItemDef {
                id: format!("Metadata/Items/Test/{name}"),
                name: name.into(),
                item_class: item_class.into(),
                drop_level: 1,
                width: 2,
                height: 3,
                tags: vec![],
                implicits: vec![],
                mod_domain: 1,
                weapon: None,
                armour: Some(ArmourBaseStats {
                    armour: 100,
                    evasion: 100,
                    energy_shield: 100,
                    ward: 0,
                    block_chance: Some(25.0),
                    movement_penalty: None,
                }),
                spirit: None,
                charm_buff: vec![],
                utility: None,
                req_str: 0,
                req_dex: 0,
                req_int: 0,
            },
        );
    }

    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![shield_line.into()],
        ..Default::default()
    };
    for (name, item_class, is_shield) in classes {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Warrior"/>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
{name}
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 2" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        let row = ledger
            .lines
            .iter()
            .find(|line| line.text.as_deref() == Some(shield_line))
            .unwrap();
        if is_shield {
            assert_eq!(row.status, LineStatus::Applied, "{item_class}: {row:?}");
        } else {
            assert_eq!(row.status, LineStatus::Inactive, "{item_class}: {row:?}");
        }
    }
}

#[test]
fn body_armour_defence_ledger_explains_absent_base_without_claiming_use() {
    let mut data = data().clone();
    // Exercise the existing conversion engine directly through a fixture
    // config entry: this text conversion has no game parser rule.
    data.config_catalog = Some(std::sync::Arc::new(
        pobr_gamedata::ruleset::ConfigCatalog::new(vec![
            serde_json::from_value(serde_json::json!({
                "var": "testDefenceConversion", "input_type": "check", "section": "Test",
                "effects": [{"target": "player", "name": "ArmourConvertToEvasion",
                    "mod_type": "BASE", "value": {"kind": "literal", "value": 100.0}}]
            }))
            .unwrap(),
        ]),
    ));
    let text = "Evasion Rating from Equipped Body Armour is halved";
    for (base, convert, applied) in [
        ("Shaman Mantle", false, false),
        ("Slipstrike Vest", false, true),
        // Converted slot bases must not be mistaken for absent Evasion.
        ("Shaman Mantle", true, true),
    ] {
        let mut build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Huntress"/>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Body
{base}
Implicits: 0
</Item><ItemSet id="1"><Slot name="Body Armour" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        build.config.raw_inputs.values.insert(
            "testDefenceConversion".into(),
            pobr_rules::rules::config_interpreter::ConfigInputValue::Bool(convert),
        );
        let options = DataOrchestratorOptions {
            extra_modifier_texts: vec![text.into()],
            ..Default::default()
        };
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        let row = ledger
            .lines
            .iter()
            .find(|line| line.text.as_deref() == Some(text))
            .unwrap();
        if applied {
            assert_eq!(
                row.status,
                LineStatus::Applied,
                "{base} conversion={convert}: {row:?}"
            );
        } else {
            assert_eq!(row.status, LineStatus::Inactive, "{row:?}");
            assert!(row.used_in.is_empty(), "{row:?}");
            let modifier = &row.modifiers[0];
            assert!(modifier.used_in.is_empty(), "{modifier:?}");
            assert_eq!(
                modifier.read_gate.as_ref().unwrap().state,
                "the equipped body armour has no base Evasion"
            );
        }
    }
}

#[test]
fn shield_defence_ledger_gates_missing_bases() {
    let data = data();
    let text = "100% increased Armour, Evasion and Energy Shield from Equipped Shield";
    fn run(data: &BuildData, text: &str, base: &str) -> LineUsage {
        let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Shield
{base}
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 2" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap();
        let options = DataOrchestratorOptions {
            extra_modifier_texts: vec![text.to_string()],
            ..Default::default()
        };
        let diagnosis = diagnose(&build, data, &options).unwrap();
        pobr_build::usage::line_usage(&diagnosis, &build, data)
    }
    fn by_name<'a>(
        ledger: &'a LineUsage,
        text: &str,
        name: &str,
    ) -> &'a pobr_build::usage::UsageModifier {
        ledger
            .lines
            .iter()
            .find(|line| line.text.as_deref() == Some(text))
            .unwrap()
            .modifiers
            .iter()
            .find(|modifier| modifier.name == name)
            .unwrap()
    }

    // Armour-only shield (Splintered Tower Shield: 18 armour, no evasion or
    // energy shield): Armour applies, Evasion and Energy Shield are inactive
    // with the missing-base gate rather than dropped.
    let armour_only = run(&data, text, "Splintered Tower Shield");
    let armour = by_name(&armour_only, text, "Armour");
    assert_eq!(armour.status, ModifierStatus::Applied, "{armour:?}");
    for (name, state) in [
        ("Evasion", "the equipped shield has no base Evasion"),
        (
            "EnergyShield",
            "the equipped shield has no base Energy Shield",
        ),
    ] {
        let modifier = by_name(&armour_only, text, name);
        assert_eq!(modifier.status, ModifierStatus::Inactive, "{modifier:?}");
        let gate = modifier.read_gate.as_ref().unwrap();
        assert_eq!(&*gate.state, state, "{modifier:?}");
        assert!(gate.config_option.is_none(), "{modifier:?}");
        assert!(
            modifier.reason.as_deref().unwrap().contains(state),
            "{modifier:?}"
        );
    }

    // Armour/Evasion shield (Hardwood Targe: 10 armour, 7 evasion): Evasion
    // applies once the shield has that base.
    let mixed = run(&data, text, "Hardwood Targe");
    for name in ["Armour", "Evasion"] {
        let modifier = by_name(&mixed, text, name);
        assert_eq!(modifier.status, ModifierStatus::Applied, "{modifier:?}");
        assert!(modifier.read_gate.is_none(), "{modifier:?}");
    }
    let energy_shield = by_name(&mixed, text, "EnergyShield");
    assert_eq!(
        energy_shield.status,
        ModifierStatus::Inactive,
        "{energy_shield:?}"
    );
    assert_eq!(
        &*energy_shield.read_gate.as_ref().unwrap().state,
        "the equipped shield has no base Energy Shield"
    );
}

#[test]
fn outranked_max_loser_is_state_gated() {
    let data = data();
    // "Defend with N% of Armour" stores `ArmourDefense` BASE N-100; the hit-taken
    // stage takes the strongest (`MAX`), so 150% (BASE 50) applies and 120%
    // (BASE 20) loses without being dropped input.
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Defend with 120% of Armour".into(),
            "Defend with 150% of Armour".into(),
        ],
        ..Default::default()
    };
    let diagnosis = diagnose(&build, &data, &options).unwrap();
    let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
    let row = |text: &str| {
        ledger
            .lines
            .iter()
            .find(|line| line.text.as_deref() == Some(text))
            .unwrap()
    };
    let winner = &row("Defend with 150% of Armour").modifiers[0];
    assert_eq!(winner.name, "ArmourDefense");
    assert_eq!(winner.status, ModifierStatus::Applied, "{winner:?}");
    assert!(winner.read_gate.is_none(), "{winner:?}");
    let loser = &row("Defend with 120% of Armour").modifiers[0];
    assert_eq!(loser.name, "ArmourDefense");
    assert_eq!(loser.status, ModifierStatus::Inactive, "{loser:?}");
    let gate = loser.read_gate.as_ref().unwrap();
    assert_eq!(
        &*gate.state, "a stronger modifier of the same name applies",
        "{loser:?}"
    );
    assert!(gate.config_option.is_none(), "{loser:?}");
    assert_eq!(
        loser.reason.as_deref(),
        Some("only the strongest ArmourDefense counts, and another is stronger"),
        "{loser:?}"
    );
}

#[test]
fn charm_recharge_start_applies_while_the_charm_is_in_the_budget() {
    // Thawing Charm: "Energy Shield Recharge starts on use". Under the
    // enabled-charm convention an in-budget charm is in effect, so the
    // recharge delay is zero (base 4 s otherwise).
    let data = data();
    let text = "Energy Shield Recharge starts on use";
    let build = parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch"/>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Nascent Hope
Thawing Charm
Implicits: 1
Used when you become Frozen
{text}
</Item><Item id="2">Rarity: RARE
Test Belt
Heavy Belt
Implicits: 1
Has 1 Charm Slot
</Item><ItemSet id="1"><Slot name="Charm 1" itemId="1" active="true"/><Slot name="Belt" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#
    ))
    .unwrap();
    let options = DataOrchestratorOptions {
        extra_modifier_texts: vec!["+100 to maximum Energy Shield".into()],
        ..Default::default()
    };
    let diagnosis = diagnose(&build, &data, &options).unwrap();
    let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
    let row = line(&ledger, "flask.charm1", text);
    assert_eq!(row.modifiers[0].name, "EnergyShieldRechargeBase", "{row:?}");
    assert_eq!(row.modifiers[0].status, ModifierStatus::Applied, "{row:?}");
    let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
    assert_eq!(
        pobr_build::display_value(session.output(), "EsRechargeDelay"),
        0.0
    );
}

#[test]
fn pale_sovereigns_demand_resolves_each_affinity_tier_by_equipped_tags() {
    // UniqueConquerorJewel{Lesser,Moderate,Greater}Affinity1 select separate
    // rewards. AffinityTypedInstructionText counts equipped items by mod tag.
    let data = data();
    let empty_build = parse_build(
        r#"<PathOfBuilding2><Build level="97" className="Ranger"/>
<Tree activeSpec="1"><Spec nodes="15438"><Sockets><Socket nodeId="15438" itemId="1"/></Sockets></Spec></Tree>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Pale Sovereign's Demand
Diamond
Implicits: 0
Grants Lesser Agility Affinity
Grants Moderate Glacial Affinity
Grants Greater Glacial Affinity
</Item><ItemSet id="1"/></Items></PathOfBuilding2>"#,
    )
    .unwrap();
    let diagnosis = diagnose(&empty_build, &data, &DataOrchestratorOptions::default()).unwrap();
    let usage = pobr_build::usage::line_usage(&diagnosis, &empty_build, &data);
    for text in [
        "Grants Lesser Agility Affinity",
        "Grants Moderate Glacial Affinity",
        "Grants Greater Glacial Affinity",
    ] {
        let row = line(&usage, "jewel.1", text);
        assert_eq!(row.status, LineStatus::Inactive, "{row:?}");
        assert!(row.modifiers.is_empty(), "{row:?}");
    }

    // Equipping one cold-tagged item unlocks #1 of both Moderate and Greater Glacial
    // Affinity while leaving Lesser Agility Affinity (speed tag) inactive.
    let cold_build = parse_build(
        r#"<PathOfBuilding2><Build level="97" className="Ranger"/>
<Tree activeSpec="1"><Spec nodes="15438"><Sockets><Socket nodeId="15438" itemId="1"/></Sockets></Spec></Tree>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Pale Sovereign's Demand
Diamond
Implicits: 0
Grants Lesser Agility Affinity
Grants Moderate Glacial Affinity
Grants Greater Glacial Affinity
</Item><Item id="2">Rarity: RARE
Frost Band
Sapphire Ring
Implicits: 1
+25% to Cold Resistance
</Item><ItemSet id="1"><Slot name="Ring 1" itemId="2"/></ItemSet></Items></PathOfBuilding2>"#,
    )
    .unwrap();
    let diagnosis = diagnose(&cold_build, &data, &DataOrchestratorOptions::default()).unwrap();
    let usage = pobr_build::usage::line_usage(&diagnosis, &cold_build, &data);
    assert_eq!(
        line(&usage, "jewel.1", "Grants Lesser Agility Affinity").status,
        LineStatus::Inactive
    );
    assert_eq!(
        line(&usage, "jewel.1", "Grants Moderate Glacial Affinity").status,
        LineStatus::Outside
    );
    assert_eq!(
        line(&usage, "jewel.1", "Grants Greater Glacial Affinity").status,
        LineStatus::Outside
    );
    assert_eq!(
        line(&usage, "jewel.1", "+20% to Cold Resistance").status,
        LineStatus::Applied
    );
}

#[test]
fn unlucky_lightning_keeps_the_charm_suffix_and_applies_to_ehp() {
    // The Black Cat, charm_enemies_extra_damage_rolls_with_lightning_damage_during_effect.
    // Utility ingestion strips the suffix, while the ledger preserves the full line.
    let text = "Lightning Damage of Enemies Hitting you is Unlucky during effect";
    let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Witch"/>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
The Black Cat
Grounding Charm
Implicits: 0
{text}
</Item><Item id="2">Rarity: NORMAL
Heavy Belt
Implicits: 1
Has 1 Charm Slot
</Item><ItemSet id="1"><Slot name="Charm 1" itemId="1" active="true"/><Slot name="Belt" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap();
    let data = data();
    let result = diagnose(&build, data, &DataOrchestratorOptions::default()).unwrap();
    assert!(
        !result
            .session
            .unsupported_modifier_texts()
            .iter()
            .any(|s| s == text)
    );
    let usage = pobr_build::usage::line_usage(&result, &build, data);
    assert_eq!(
        line(&usage, "flask.charm1", text).status,
        LineStatus::Applied
    );
}

#[test]
fn weapon_ignite_spread_preserves_multiline_text_and_gates_on_igniting_weapon() {
    // The Flame of Hope wraps local_ignite_proliferation_radius across two
    // lines. Its faster-spread transfer is a separate effect.
    let first = "Ignites inflicted with this Weapon Spread to other";
    let second = "Enemies that stay within 2 metres for 0.5 seconds";
    let faster =
        "Modifiers which make Ignite deal damage faster also affect how quickly it Spreads";
    let usage = ledger(data(), &[], &[first, second, faster]);
    for text in [format!("{first}\n{second}"), faster.into()] {
        let row = line(&usage, "item.amulet.explicit", &text);
        assert_eq!(row.status, LineStatus::Inactive, "{row:?}");
    }
    let broken = ledger(data(), &[], &[first, "+10 to maximum Life", second]);
    for text in [first, second] {
        assert_eq!(
            line(&broken, "item.amulet.explicit", text).status,
            LineStatus::Unparsed
        );
    }
}

#[test]
fn miscellaneous_lines_distinguish_unmodelled_no_effect_and_external_readers() {
    let data = data();
    let cases = [
        ("Grants 3 additional Skill Slots", LineStatus::NoEffect),
        ("25% increased Knockback Distance", LineStatus::NoEffect),
        (
            "You discovered Maligaro's Workshop and stole the Black Venom, granting:",
            LineStatus::NoEffect,
        ),
        (
            "• Chaos area damage dealt when Extracting Impales inflicts Neurotoxin",
            LineStatus::Inactive,
        ),
        (
            "Withered does not expire on Enemies Ignited by you",
            LineStatus::Inactive,
        ),
        (
            "Withered you inflict has infinite Duration",
            LineStatus::Inactive,
        ),
        (
            "Abyssal Wasting you inflict has Infinite Duration",
            LineStatus::Inactive,
        ),
        ("Extra blood", LineStatus::Unmodelled),
        ("Purifies on Killing Blow", LineStatus::Inactive),
        (
            "20% chance for Damage of Enemies Hitting you to be Unlucky",
            LineStatus::Applied,
        ),
        ("Grants 1 Passive Skill Point", LineStatus::Applied),
        (
            "Remembrancing 1234 songworthy deeds by the line of Vorana",
            LineStatus::Applied,
        ),
    ];
    let texts: Vec<_> = cases.iter().map(|(text, _)| *text).collect();
    let usage = ledger(&data, &[], &texts);
    for (text, expected) in cases {
        let row = line(&usage, "item.amulet.explicit", text);
        assert_eq!(row.status, expected, "{row:?}");
        if matches!(
            text,
            "Grants 1 Passive Skill Point"
                | "Remembrancing 1234 songworthy deeds by the line of Vorana"
        ) {
            assert!(
                row.modifiers
                    .iter()
                    .all(|modifier| modifier.status == ModifierStatus::Outside),
                "{row:?}"
            );
        }
    }
}

#[test]
fn consumed_power_charge_bonus_has_existing_config_controls() {
    let data = data();
    let text = "20% increased Critical Damage Bonus if you've consumed a Power Charge Recently";
    let run = |enabled: bool, minimum: u32| {
        let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="usePowerCharges" boolean="{enabled}"/><Input name="overridePowerCharges" number="1"/></Config>
</PathOfBuilding2>"#)).unwrap();
        let options = DataOrchestratorOptions {
            extra_modifier_texts: vec![text.into(), format!("+{minimum} to Minimum Power Charges")],
            ..Default::default()
        };
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        let row = ledger
            .lines
            .iter()
            .find(|row| row.text.as_deref() == Some(text))
            .unwrap();
        let modifier = &row.modifiers[0];
        if enabled && minimum == 0 {
            assert_eq!(modifier.status, ModifierStatus::Applied, "{row:?}");
            assert_eq!(modifier.applied, Some(20.0), "{row:?}");
            assert!(modifier.read_gate.is_none(), "{row:?}");
        } else {
            assert_eq!(modifier.status, ModifierStatus::Inactive, "{row:?}");
            assert_eq!(
                modifier
                    .read_gate
                    .as_ref()
                    .unwrap()
                    .config_option
                    .as_deref(),
                Some("usePowerCharges"),
                "{row:?}"
            );
        }
        diagnosis.session.output().crit_multiplier
    };
    // critical_hit_damage_bonus_+%_if_consumed_power_charge_recently = 20.
    // Existing snapshot convention: one removable charge enables the bonus;
    // minimum charges cannot be consumed, and the bonus does not scale by count.
    let off = run(false, 0);
    assert!((run(true, 0) - (1.0 + (off - 1.0) * 1.2)).abs() < 1e-9);
    assert_eq!(run(true, 1), off);
}

#[test]
fn every_charge_multiplier_input_has_an_off_on_ledger_fixture() {
    use pobr_calc::calc::survivability::{CHARGE_MULTIPLIER_INPUTS, ChargeKind};
    let data = data();
    for &(kind, _, _) in CHARGE_MULTIPLIER_INPUTS {
        let (charge, use_option, override_option) = match kind {
            ChargeKind::Power => ("Power", "usePowerCharges", "overridePowerCharges"),
            ChargeKind::Frenzy => ("Frenzy", "useFrenzyCharges", "overrideFrenzyCharges"),
            ChargeKind::Endurance => (
                "Endurance",
                "useEnduranceCharges",
                "overrideEnduranceCharges",
            ),
        };
        // Generalized parser fixtures for both count paths. At 2 charges a
        // per-charge 20% bonus is 40%; the recently-consumed bonus caps at 20%.
        let article = if kind == ChargeKind::Endurance {
            "an"
        } else {
            "a"
        };
        let texts = [
            format!("20% increased Critical Damage Bonus per {charge} Charge"),
            format!(
                "20% increased Critical Damage Bonus if you've consumed {article} {charge} Charge Recently"
            ),
        ];
        for enabled in [false, true] {
            let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="{use_option}" boolean="{enabled}"/><Input name="{override_option}" number="2"/></Config>
</PathOfBuilding2>"#)).unwrap();
            let diagnosis = diagnose(
                &build,
                &data,
                &DataOrchestratorOptions {
                    extra_modifier_texts: texts.to_vec(),
                    ..Default::default()
                },
            )
            .unwrap();
            let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
            for (text, amount) in texts.iter().zip([40.0, 20.0]) {
                let row = ledger
                    .lines
                    .iter()
                    .find(|row| row.text.as_deref() == Some(text))
                    .unwrap();
                let modifier = &row.modifiers[0];
                if enabled {
                    assert_eq!(modifier.status, ModifierStatus::Applied, "{row:?}");
                    assert_eq!(modifier.applied, Some(amount), "{row:?}");
                    assert!(modifier.read_gate.is_none(), "{row:?}");
                } else {
                    assert_eq!(modifier.status, ModifierStatus::Inactive, "{row:?}");
                    assert_eq!(
                        modifier
                            .read_gate
                            .as_ref()
                            .unwrap()
                            .config_option
                            .as_deref(),
                        Some(use_option),
                        "{row:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn aldur_runes_leave_the_finished_weapon_and_its_crafts_intact() {
    // dummy_display_stat_rune_fire_convert and _cold_convert describe
    // socketing. Fractured modifiers retain their element (0.5.1 Hotfix 8).
    let fire =
        "Transforms all Cold and Lightning modifiers on the item into equivalent Fire modifiers";
    let cold =
        "When socketed, transforms all Fire and Lightning modifiers to equivalent Cold modifiers";
    let craft = "Can have 1 additional Crafted Modifier";
    let data = data();
    let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Mercenary" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="RapidShotPlayer" level="20" enabled="true"/></Skill></Skills>
<Items><Item id="1">Rarity: RARE
Test Core
Infernal Crossbow
Sockets: S S
Rune: Passion of Aldur
Rune: Astrid's Creativity
Implicits: 2
{{enchant}}{{rune}}{fire}
{{enchant}}{{rune}}{craft}
{{fractured}}Adds 12 to 194 Lightning Damage
Adds 129 to 202 Fire Damage
{{crafted}}+3 to Level of all Attack Skills
{{crafted}}25% increased Magnitude of Ailments you inflict
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#)).unwrap();
    let diagnosis = diagnose(&build, data, &Default::default()).unwrap();
    let usage = pobr_build::usage::line_usage(&diagnosis, &build, data);
    for text in [fire, craft] {
        assert_eq!(
            line(&usage, "item.weapon1.enchant", text).status,
            LineStatus::NoEffect
        );
    }
    for (section, text, name, value) in [
        (
            "item.weapon1.explicit",
            "Adds 12 to 194 Lightning Damage",
            "LightningDamageMax",
            194.0,
        ),
        (
            "item.weapon1.explicit",
            "Adds 129 to 202 Fire Damage",
            "FireDamageMax",
            202.0,
        ),
        (
            "item.weapon1.enchant",
            "25% increased Magnitude of Ailments you inflict",
            "AilmentMagnitude",
            25.0,
        ),
    ] {
        let row = line(&usage, section, text);
        assert!(
            row.modifiers
                .iter()
                .any(|m| m.name == name && m.value == pobr_build::usage::UsageValue::Number(value))
        );
    }
    assert_eq!(
        line(
            &usage,
            "item.weapon1.enchant",
            "+3 to Level of all Attack Skills"
        )
        .status,
        LineStatus::Outside
    );
    let instability = "Desecration makes this item unstable";
    let usage = ledger(data, &[], &[cold, instability]);
    for text in [cold, instability] {
        assert_eq!(
            line(&usage, "item.amulet.explicit", text).status,
            LineStatus::NoEffect
        );
    }
}

#[test]
fn utility_followups_model_totem_limits_and_keep_crafting_no_effect() {
    let data = data();
    let ledger = ledger(
        &data,
        &[],
        &[
            "Your Totem Limit is doubled",
            "Corrupting will always result in change",
        ],
    );
    let doubled = line(
        &ledger,
        "item.amulet.explicit",
        "Your Totem Limit is doubled",
    );
    assert_eq!(doubled.status, LineStatus::Applied);
    assert_eq!(doubled.modifiers[0].name, "ActiveTotemLimit");
    assert_eq!(
        line(
            &ledger,
            "item.amulet.explicit",
            "Corrupting will always result in change"
        )
        .status,
        LineStatus::NoEffect
    );
}

#[test]
fn stun_buildup_lines_have_a_reader_and_mauling_stuns_uses_the_distance_gate() {
    let data = data();
    let text = "40% increased Stun Buildup against enemies within 2 metres";
    for (distance, expected) in [
        (10, ModifierStatus::Applied),
        (20, ModifierStatus::Applied),
        (21, ModifierStatus::Inactive),
    ] {
        let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Facebreaker
Stocky Mitts
Implicits: 0
50% increased Stun Buildup
</Item><ItemSet id="1"><Slot name="Gloves" itemId="1"/></ItemSet></Items>
<Config><Input name="enemyDistance" number="{distance}"/></Config></PathOfBuilding2>"#)).unwrap();
        let options = DataOrchestratorOptions {
            mode_effective: true,
            extra_modifier_texts: vec!["15% increased Stun Buildup".into(), text.into()],
            ..Default::default()
        };
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        assert!(diagnosis.session.output().heavy_stun_buildup_avg > 0.0);
        let usage = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        let plain = usage
            .lines
            .iter()
            .find(|row| row.text.as_deref() == Some("15% increased Stun Buildup"))
            .unwrap();
        assert_eq!(
            plain.modifiers[0].status,
            ModifierStatus::Applied,
            "{plain:?}"
        );
        let facebreaker = line(&usage, "item.gloves.explicit", "50% increased Stun Buildup");
        assert_eq!(
            facebreaker.modifiers[0].status,
            ModifierStatus::Applied,
            "{facebreaker:?}"
        );
        let row = usage
            .lines
            .iter()
            .find(|row| row.text.as_deref() == Some(text))
            .unwrap();
        assert_eq!(row.modifiers[0].status, expected, "{row:?}");
        if expected == ModifierStatus::Inactive {
            assert_eq!(
                row.modifiers[0]
                    .read_gate
                    .as_ref()
                    .unwrap()
                    .config_option
                    .as_deref(),
                Some("enemyDistance")
            );
        }
    }
}

#[test]
fn heavy_stun_uses_loaded_boss_poise_and_the_dazed_configuration() {
    let data = data();
    assert_eq!(data.constants.boss_poise_thresholds.pinnacle, 1700);
    let run = |dazed| {
        let build = parse_build(&format!(r#"<PathOfBuilding2>
<Build level="83" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Config><Input name="conditionEnemyDazed" boolean="{dazed}"/></Config>
</PathOfBuilding2>"#)).unwrap();
        let options = DataOrchestratorOptions {
            mode_effective: true,
            enemy_tier: pobr_data::monster::EnemyTier::Pinnacle,
            enemy_level: 83,
            ..Default::default()
        };
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        let detail = diagnosis
            .session
            .derived_detail("HeavyStunBuildupAvg")
            .unwrap();
        let threshold = detail
            .inputs
            .iter()
            .find(|(k, _)| k == "EnemyPoiseThreshold")
            .unwrap()
            .1;
        // Official level 83 poise 248540, unique rarity 6x, Xesht 17x.
        assert_eq!(threshold, 25_351_080.0);
        diagnosis.session.output().heavy_stun_buildup_avg
    };
    let ordinary = run(false);
    assert!(ordinary > 0.0);
    assert!((run(true) - ordinary * 1.5).abs() < 1e-9);
}

#[test]
fn pin_source_lines_have_a_reader_and_only_enabled_types_build_pin() {
    let data = data();
    let weapon_line = "All Damage from Hits with this Weapon Contributes to Pin Buildup";
    let run = |weapon_lines: &str, extra: &[&str]| {
        let build = parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Huntress" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Pin Test Spear
Hardwood Spear
Implicits: 0
{weapon_lines}
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#
        ))
        .unwrap();
        let options = DataOrchestratorOptions {
            mode_effective: true,
            extra_modifier_texts: extra.iter().map(|line| line.to_string()).collect(),
            ..Default::default()
        };
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        let usage = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        (diagnosis.session.output().pin_buildup_avg, usage)
    };
    // Nothing enables Pin: the hit builds none.
    let (none, _) = run("", &[]);
    assert_eq!(none, 0.0);
    // Physical Damage is Pinning (base_physical_damage_can_pin) and the increase
    // are both consumed by PinBuildupAvg.
    let extra = ["Physical Damage is Pinning", "30% increased Pin Buildup"];
    let (physical, usage) = run("", &extra);
    assert!(physical > 0.0, "{physical}");
    for text in extra {
        let row = usage
            .lines
            .iter()
            .find(|row| row.text.as_deref() == Some(text))
            .unwrap();
        assert_eq!(
            row.modifiers[0].status,
            ModifierStatus::Applied,
            "{text}: {row:?}"
        );
    }
    let (plain, _) = run("", &["Physical Damage is Pinning"]);
    // The boss poise threshold is large, so the shared 9-decimal rounding of the
    // per-damage percentage limits the ratio to about 1e-4.
    assert!((physical / plain - 1.3).abs() < 1e-3, "{physical} {plain}");
    // The weapon's own line enables every damage type of that hand's hits.
    let (weapon, usage) = run(weapon_line, &[]);
    assert!(weapon >= plain, "{weapon} {plain}");
    let row = line(&usage, "item.weapon1.explicit", weapon_line);
    assert_eq!(row.modifiers[0].status, ModifierStatus::Applied, "{row:?}");
    // A spell-only critical source on an attack is read but has no effect.
    let spell_line = "Physical Spell Critical Hits build Pin";
    let (spell, usage) = run("", &[spell_line]);
    assert_eq!(spell, 0.0);
    let row = usage
        .lines
        .iter()
        .find(|row| row.text.as_deref() == Some(spell_line))
        .unwrap();
    assert_ne!(row.modifiers[0].status, ModifierStatus::Unread, "{row:?}");
}

#[test]
fn self_debuff_modifier_views_read_each_previously_unmodelled_line() {
    let data = data();
    let texts = [
        "30% reduced effect of Curses on you",
        "50% reduced Duration of Bleeding on You",
        "20% reduced Duration of Ailments on You",
        "Immune to Corrupted Blood",
        "Immune to Maim",
        "Flammability cannot be inflicted on you",
        "Immune to Hinder",
    ];
    let usage = ledger(&data, &[], &texts);
    for text in texts {
        let row = line(&usage, "item.amulet.explicit", text);
        assert_eq!(row.status, LineStatus::Applied, "{row:?}");
        assert!(
            row.modifiers
                .iter()
                .all(|m| m.status == ModifierStatus::Applied),
            "{row:?}"
        );
    }
}

/// A flask line the parser read only in part applies nothing and is listed as
/// unparsed. The Life flask recovery prefix now has a rule, but an unknown
/// trailing condition must not turn either line into an unconditional effect.
#[test]
fn partially_parsed_flask_lines_are_unparsed_and_apply_nothing() {
    let data = data();
    let lines = [
        "3% more Life Flask Recovery while testing an unknown condition",
        "2% more Mana Flask Recovery while testing an unknown condition",
    ];
    let build = parse_build(&format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: MAGIC
Undiluted Ultimate Life Flask
Implicits: 0
{}
</Item><ItemSet id="1"><Slot name="Flask 1" itemId="1" active="true"/></ItemSet></Items>
</PathOfBuilding2>"#,
        lines.join("\n")
    ))
    .unwrap();
    let diagnosis = diagnose(&build, &data, &DataOrchestratorOptions::default()).unwrap();
    let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
    for text in lines {
        let row = line(&ledger, "flask.flask1", text);
        assert_eq!(row.status, LineStatus::Unparsed, "{row:?}");
        assert!(row.modifiers.is_empty(), "{row:?}");
        assert!(
            diagnosis
                .unparsed_lines
                .iter()
                .any(|unparsed| unparsed == text),
            "{text} is in the unsupported list: {:?}",
            diagnosis.unparsed_lines
        );
    }
}

/// The three lines that used to parse to a wrong modifier plus leftover text now have rules.
/// "88% more Recovery if used while on Low Mana" (game stat
/// `local_flask_amount_to_recover_+%_when_on_low_mana`) is a MORE on the flask's own recovery
/// gated on the `LowMana` condition: it is `inactive` until `conditionLowMana` is set, then
/// `applied`, and the flask's recovery rises by exactly 88%. "Removes 15% of Life Recovered
/// from Mana when used" is the local utility property behind `Flask1ManaRemovedOnUse`
/// (15% of the Life flask's total recovery, per use), and the Forsaken Bangle line "50% of
/// Chaos damage you prevent when Hit Recouped as Life and Mana during effect" feeds the
/// Chaos prevented-damage recoup of Life and Mana (`LifeRecoupRate` / `ManaRecoupRate`); both
/// are `applied`.
#[test]
fn low_pool_flask_recovery_applies_under_the_matching_condition() {
    let data = data();
    let low_mana = "88% more Recovery if used while on Low Mana";
    let removes = "Removes 15% of Life Recovered from Mana when used";
    let chaos_recoup =
        "50% of Chaos damage you prevent when Hit Recouped as Life and Mana during effect";
    let build = |config: &str| {
        parse_build(&format!(
            r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: MAGIC
Undiluted Ultimate Life Flask
Implicits: 0
{removes}
</Item><Item id="2">Rarity: MAGIC
Undiluted Ultimate Mana Flask
Implicits: 0
{low_mana}
</Item><Item id="3">Rarity: UNIQUE
Forsaken Bangle
Amethyst Charm
Implicits: 1
Used when you take Chaos damage from a Hit
{chaos_recoup}
</Item><Item id="4">Rarity: RARE
Test Belt
Heavy Belt
Implicits: 1
Has 1 Charm Slot
</Item><ItemSet id="1"><Slot name="Flask 1" itemId="1" active="true"/><Slot name="Flask 2" itemId="2" active="true"/><Slot name="Charm 1" itemId="3" active="true"/><Slot name="Belt" itemId="4"/></ItemSet></Items>
<Config>{config}</Config>
</PathOfBuilding2>"#
        ))
        .unwrap()
    };
    let options = DataOrchestratorOptions::default();
    let run = |config: &str| {
        let build = build(config);
        let diagnosis = diagnose(&build, &data, &options).unwrap();
        let ledger = pobr_build::usage::line_usage(&diagnosis, &build, &data);
        let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
        let stats = session.output().utility_stats.clone();
        (diagnosis, ledger, stats)
    };

    let (diagnosis, ledger, off_stats) = run("");
    let off_recovery = off_stats["Flask2Recovery"];
    for text in [low_mana, removes, chaos_recoup] {
        assert!(
            !diagnosis.unparsed_lines.iter().any(|line| line == text),
            "{text} is no longer unsupported: {:?}",
            diagnosis.unparsed_lines
        );
    }
    let row = line(&ledger, "flask.flask2", low_mana);
    assert_eq!(row.status, LineStatus::Inactive, "{row:?}");
    assert_eq!(row.modifiers.len(), 1, "{row:?}");
    assert_eq!(row.modifiers[0].status, ModifierStatus::Inactive, "{row:?}");
    assert!(
        row.modifiers[0]
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("LowMana")),
        "{row:?}"
    );
    let row = line(&ledger, "flask.flask1", removes);
    assert_eq!(row.status, LineStatus::Applied, "{row:?}");
    assert_eq!(row.modifiers.len(), 1, "{row:?}");
    let row = line(&ledger, "flask.charm1", chaos_recoup);
    assert_eq!(row.status, LineStatus::Applied, "{row:?}");
    assert_eq!(row.modifiers.len(), 2, "{row:?}");
    assert!(
        row.modifiers
            .iter()
            .all(|modifier| modifier.status == ModifierStatus::Applied),
        "{row:?}"
    );
    // The Life flask line removes exactly 15% of that flask's total recovery from Mana per use.
    let stats = &off_stats;
    let life_flask_recovery = stats["Flask1Recovery"];
    assert!(life_flask_recovery > 0.0, "{life_flask_recovery}");
    assert!(
        (stats["Flask1ManaRemovedOnUse"] - 0.15 * life_flask_recovery).abs() < 1e-9,
        "{stats:?}"
    );
    assert_eq!(stats["Flask1LifeRemovedOnUse"], 0.0);
    assert_eq!(stats["Flask2ManaRemovedOnUse"], 0.0);
    assert_eq!(stats["Flask2LifeRemovedOnUse"], 0.0);

    // With the Low Mana state configured the same line is applied and the flask recovers 88%
    // more: the Ultimate Mana Flask's recovery is multiplied by exactly 1.88.
    let (_, ledger, on_stats) = run(r#"<Input name="conditionLowMana" boolean="true"/>"#);
    let on_recovery = on_stats["Flask2Recovery"];
    let row = line(&ledger, "flask.flask2", low_mana);
    assert_eq!(row.status, LineStatus::Applied, "{row:?}");
    assert!(off_recovery > 0.0, "{off_recovery}");
    assert!(
        (on_recovery / off_recovery - 1.88).abs() < 1e-9,
        "{on_recovery} / {off_recovery}"
    );
}

/// Free modifier texts (`extra_modifier_texts`) follow the same rule: the partly read
/// line "1% more Life Flask Recovery" is reported as unsupported and is not stored as a
/// 1% more maximum Life modifier; the whole-line "1% more maximum Life" is.
#[test]
fn partially_parsed_extra_text_is_unparsed_and_applies_nothing() {
    let data = data();
    let text = "1% more Life Flask Recovery";
    let build = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let with = |line: Option<&str>| {
        let options = DataOrchestratorOptions {
            extra_modifier_texts: line.map(str::to_string).into_iter().collect(),
            ..Default::default()
        };
        let session = pobr_build::calculate_with_data_session(&build, &data, &options).unwrap();
        (
            pobr_build::display_value(session.output(), "Life"),
            session.unsupported_modifier_texts().to_vec(),
        )
    };
    let (base_life, base_unsupported) = with(None);
    assert!(base_life > 0.0);
    assert!(base_unsupported.is_empty(), "{base_unsupported:?}");

    let (life, unsupported) = with(Some(text));
    assert_eq!(life, base_life, "the partial line changed Life");
    assert_eq!(unsupported, vec![text.to_string()]);

    // The same wording read completely does apply: 1% more Life.
    let (more_life, unsupported) = with(Some("1% more maximum Life"));
    assert!(unsupported.is_empty(), "{unsupported:?}");
    assert!(
        (more_life / base_life - 1.01).abs() < 0.001,
        "{more_life} / {base_life}"
    );
}

#[test]
fn unobserved_events_keep_their_text_and_are_never_no_effect() {
    // Stats for monster modifier theft, Shrine buffs and unmodelled triggers
    // describe an event without a static model, not zero-effect text.
    let events = [
        "On Killing a Rare monster, a random Linked Minion gains its Modifiers for 60 seconds",
        "When you kill a Rare monster, you gain its Modifiers for 60 seconds",
        "Every 10 seconds, gain a random non-damaging Shrine buff for 20 seconds",
        "When stealing Siphons Flask Charges, instead gain a random Abyss Modifier for 20 seconds",
    ];
    let configurable = [
        "Trigger Blood Nova when you use a Life Flask",
        "Trigger Curtain Call when your Marks Activate",
        "Spend a Power Charge if able when you Hit an enemy to Trigger Moonbeams",
        "Hits with this Weapon have 6% chance to Trigger Molten Shower per 25 Strength",
        "Gain 1 Crushing Pressure every 0.25 seconds while stationary, up to a maximum of 15",
    ];
    let usage = ledger(data(), &[], &configurable);
    for text in configurable {
        let row = line(&usage, "item.amulet.explicit", text);
        assert!(
            matches!(row.status, LineStatus::Inactive | LineStatus::Applied),
            "{row:?}"
        );
    }
    let usage = ledger(data(), &[], &events);
    for text in events {
        let row = line(&usage, "item.amulet.explicit", text);
        assert_eq!(row.status, LineStatus::Unmodelled, "{row:?}");
    }
    let build = parse_build(
        r#"<PathOfBuilding2><Build level="95" className="Shadow"/>
<Tree activeSpec="1"><Spec nodes="31129,38263,5660" treeVersion="1_0"/></Tree>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let d = diagnose(&build, data(), &DataOrchestratorOptions::default()).unwrap();
    let usage = pobr_build::usage::line_usage(&d, &build, data());
    for (node, index, expected) in [
        (31129, 0, LineStatus::Inactive),
        (38263, 1, LineStatus::Inactive),
        (5660, 0, LineStatus::Inactive),
    ] {
        let raw = &data().passive_nodes[&node].stats[index];
        let row = line(&usage, &format!("node.{node}"), raw);
        assert_eq!(row.status, expected, "{row:?}");
    }
    let heading = &data().passive_nodes[&38263].stats[0];
    assert_eq!(
        line(&usage, "node.38263", heading).status,
        LineStatus::NoEffect
    );
}

#[test]
fn resource_generation_lines_report_state_gates_and_conditions() {
    let lines = [
        "Gain an additional Charge when you gain a Charge",
        "20% chance to gain a Power Charge on Hit",
        "Lose all Power Charges on reaching maximum Power Charges",
        "Shocks you when you reach maximum Power Charges",
        "Gain a Power Charge every Second if you haven't lost Power Charges Recently",
        "Allies in your Presence Regenerate 5 Rage per second if you have gained Rage Recently",
        "+15 maximum Rage if you've used a Skill that Requires Glory in the past 20 seconds",
        "Skills which require Glory generate 3 Glory every 2 seconds",
        "Regenerate 3 Darkness per second",
    ];
    let off = ledger(data(), &[], &lines);
    for text in [
        "Gain an additional Charge when you gain a Charge",
        "20% chance to gain a Power Charge on Hit",
        "Regenerate 3 Darkness per second",
    ] {
        assert_eq!(
            line(&off, "item.amulet.explicit", text).status,
            LineStatus::Applied,
            "{text}"
        );
    }
    for (text, expected_config) in [
        (
            "Lose all Power Charges on reaching maximum Power Charges",
            Some("powerChargeMaximumElapsedSeconds"),
        ),
        (
            "Shocks you when you reach maximum Power Charges",
            Some("powerChargeMaximumElapsedSeconds"),
        ),
        (
            "Gain a Power Charge every Second if you haven't lost Power Charges Recently",
            None,
        ),
        (
            "Allies in your Presence Regenerate 5 Rage per second if you have gained Rage Recently",
            None,
        ),
        (
            "+15 maximum Rage if you've used a Skill that Requires Glory in the past 20 seconds",
            None,
        ),
        (
            "Skills which require Glory generate 3 Glory every 2 seconds",
            None,
        ),
    ] {
        let row = line(&off, "item.amulet.explicit", text);
        assert_eq!(row.status, LineStatus::Inactive, "{text}: {row:?}");
        if let Some(option) = expected_config {
            assert_eq!(
                row.modifiers[0]
                    .read_gate
                    .as_ref()
                    .and_then(|gate| gate.config_option.as_deref()),
                Some(option),
                "{text}: {row:?}"
            );
        }
    }
    let configured_xml = format!(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" ascendClassName="None" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec nodes="20686"/></Tree>
<Skills defaultGemLevel="20" activeSkillSet="1"><SkillSet id="1"><Skill enabled="true" mainActiveSkill="1"><Gem skillId="WarBannerReservationPlayer" level="20" quality="0" enabled="true"/></Skill></SkillSet></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Beads
Gold Amulet
Implicits: 0
{}
</Item><ItemSet id="1"><Slot name="Amulet" itemId="1"/></ItemSet></Items>
<Config>
<Input name="powerChargeMaximumElapsedSeconds" number="0"/>
<Input name="conditionNoPowerChargeLossRecently" boolean="true"/>
<Input name="conditionGainedRageRecently" boolean="true"/>
<Input name="conditionUsedGlorySkillPast20Seconds" boolean="true"/>
</Config>
</PathOfBuilding2>"#,
        lines.join("\n")
    );
    let configured = parse_build(&configured_xml).expect("parse configured build");
    let configured_diag =
        diagnose(&configured, data(), &DataOrchestratorOptions::default()).expect("diagnose");
    let on = pobr_build::usage::line_usage(&configured_diag, &configured, data());
    for text in [
        "Lose all Power Charges on reaching maximum Power Charges",
        "Shocks you when you reach maximum Power Charges",
        "Gain a Power Charge every Second if you haven't lost Power Charges Recently",
        "Allies in your Presence Regenerate 5 Rage per second if you have gained Rage Recently",
        "+15 maximum Rage if you've used a Skill that Requires Glory in the past 20 seconds",
        "Skills which require Glory generate 3 Glory every 2 seconds",
    ] {
        let row = line(&on, "item.amulet.explicit", text);
        assert_eq!(row.status, LineStatus::Applied, "{text}: {row:?}");
    }
    // Reaper's Touch (12799) and Soul Collector (29307) are now applied stack sources.
    let shadow = parse_build(
        r#"<PathOfBuilding2><Build level="95" className="Shadow"/>
<Tree activeSpec="1"><Spec nodes="12799,29307" treeVersion="1_0"/></Tree>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let d = diagnose(&shadow, data(), &DataOrchestratorOptions::default()).unwrap();
    let usage = pobr_build::usage::line_usage(&d, &shadow, data());
    for node in [12799, 29307] {
        let raw = &data().passive_nodes[&node].stats[0];
        let row = line(&usage, &format!("node.{node}"), raw);
        assert_eq!(row.status, LineStatus::Applied, "{node}: {row:?}");
    }
}

#[test]
fn batch_23_c_ledger_gates_and_recognised_lines() {
    let data = data();
    // 1. Active EnergyShield OVERRIDE gates INC EnergyShield (e.g. Geofri's Sanctuary / Revered Vestments).
    let override_build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="WolfPackPlayer" level="19" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Geofri's Sanctuary
Revered Vestments
Implicits: 0
Your maximum Energy Shield is equal to 200% of your Strength
</Item><ItemSet id="1"><Slot name="Body Armour" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let d = diagnose(
        &override_build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "10% increased Armour, Evasion and Energy Shield while your Companion is in your Presence"
                    .into(),
            ],
            ..Default::default()
        },
    )
    .unwrap();
    let usage = pobr_build::usage::line_usage(&d, &override_build, data);
    let es_mod = usage
        .lines
        .iter()
        .flat_map(|l| &l.modifiers)
        .find(|m| m.name == "EnergyShield" && m.mod_type == "INC")
        .expect("EnergyShield INC mod");
    assert_eq!(es_mod.status, ModifierStatus::Inactive);
    assert!(
        es_mod
            .read_gate
            .as_ref()
            .is_some_and(|g| g.state.contains("OVERRIDE")),
        "expected OVERRIDE state gate, got {es_mod:?}"
    );

    // 2. Empty Body Armour -> EvasionOnbodyarmour == 0 gets equipment state gate.
    let no_body_build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let d = diagnose(
        &no_body_build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![
                "+1 to Maximum Energy Shield per 12 Item Evasion on Equipped Body Armour".into(),
            ],
            ..Default::default()
        },
    )
    .unwrap();
    let usage = pobr_build::usage::line_usage(&d, &no_body_build, data);
    let ward_mod = usage
        .lines
        .iter()
        .flat_map(|l| &l.modifiers)
        .find(|m| m.name == "EnergyShield" && m.mod_type == "BASE")
        .expect("Spectral Ward mod");
    assert_eq!(ward_mod.status, ModifierStatus::Inactive);
    assert!(
        ward_mod
            .read_gate
            .as_ref()
            .is_some_and(|g| g.config_option.is_none() && g.state.contains("EvasionOnbodyarmour")),
        "expected equipment state gate, got {ward_mod:?}"
    );

    // 3. FireDamage per Rage with 0 Rage on a Fire skill is config-gated on multiplierRage.
    let d = diagnose(
        &no_body_build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Every Rage also grants 1% increased Fire Damage".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let usage = pobr_build::usage::line_usage(&d, &no_body_build, data);
    let fire_mod = usage
        .lines
        .iter()
        .flat_map(|l| &l.modifiers)
        .find(|m| m.name == "FireDamage" && m.mod_type == "INC")
        .expect("FireDamage per Rage mod");
    assert_eq!(fire_mod.status, ModifierStatus::Inactive);
    assert_eq!(
        fire_mod
            .read_gate
            .as_ref()
            .and_then(|g| g.config_option.as_deref()),
        Some("multiplierRage"),
        "expected multiplierRage config gate, got {fire_mod:?}"
    );

    // 4. Skeletal Warrior Minion item grant resolves cleanly to Outside (synthesizes SummonSkeletalWarriorsPlayer).
    let sceptre_build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: NORMAL
Rattling Sceptre
Implicits: 1
Grants Skill: Level 13 Skeletal Warrior Minion
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let d = diagnose(&sceptre_build, data, &DataOrchestratorOptions::default()).unwrap();
    let usage = pobr_build::usage::line_usage(&d, &sceptre_build, data);
    let grant = line(
        &usage,
        "item.weapon1.implicit",
        "Grants Skill: Level 13 Skeletal Warrior Minion",
    );
    assert_eq!(grant.status, LineStatus::Outside, "{grant:?}");
    assert!(
        d.session
            .output()
            .minions
            .iter()
            .any(|m| m.summoned_by == "SummonSkeletalWarriorsPlayer"),
        "expected synthesized Skeletal Warrior minion"
    );

    // 5. Vestige of Darkness Bodach line is honestly classified as Unmodelled.
    let bodach_build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Vestige of Darkness
Gold Amulet
Implicits: 0
The Bodach haunts your Presence
</Item><ItemSet id="1"><Slot name="Amulet" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let d = diagnose(&bodach_build, data, &DataOrchestratorOptions::default()).unwrap();
    let usage = pobr_build::usage::line_usage(&d, &bodach_build, data);
    let bodach = line(
        &usage,
        "item.amulet.explicit",
        "The Bodach haunts your Presence",
    );
    assert_eq!(bodach.status, LineStatus::Unmodelled, "{bodach:?}");

    // 6. Corona of the Red Sun wrapped ally life leech joins into one Applied line.
    let corona_build = parse_build(
        r#"<PathOfBuilding2><Build level="80" className="Warrior" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="MeleePlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: UNIQUE
Corona of the Red Sun
Test Helmet
Implicits: 0
Leeching Life from your Hits causes Allies in your Presence to
also Leech the same amount of Life
</Item><Item id="2">Rarity: NORMAL
Shortsword
Implicits: 0
</Item><ItemSet id="1"><Slot name="Helmet" itemId="1"/><Slot name="Weapon 1" itemId="2"/></ItemSet></Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let d = diagnose(
        &corona_build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec!["Leech 10% of Physical Attack Damage as Life".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let usage = pobr_build::usage::line_usage(&d, &corona_build, data);
    let joined = usage
        .lines
        .iter()
        .find(|l| {
            l.text
                .as_deref()
                .is_some_and(|t| t.contains("causes Allies in your Presence to"))
        })
        .expect("joined Corona line");
    assert_eq!(joined.status, LineStatus::Applied, "{joined:?}");
    let shared = pobr_build::display_value(d.session.output(), "AllySharedLifeLeechGainRate");
    let own = pobr_build::display_value(d.session.output(), "LifeLeechGainRate");
    assert!(
        own > 0.0 && (shared - own).abs() < 1e-6,
        "{shared} vs {own}"
    );
}

#[test]
fn mods23_b_ledger_gates_unpacked_charms_no_effect_and_unmodelled() {
    let data = data();
    // 1. Over-limit charm carrier: nested known modifiers report Inactive + read_gate
    //    (not NoModifier), while an unimplemented modifier name stays Unread.
    let charm_xml = r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1">
<Item id="1">Rarity: MAGIC
Thawing Charm
Implicits: 1
Used when you become Frozen
Immune to Freeze
</Item>
<Item id="2">Rarity: MAGIC
Thawing Charm
Implicits: 1
Used when you become Frozen
Cannot be Stunned
Cannot be Knocked Back
</Item>
<ItemSet id="1">
  <Slot name="Charm 1" itemId="1" active="true"/>
  <Slot name="Charm 2" itemId="2" active="true"/>
</ItemSet>
</Items>
</PathOfBuilding2>"#;
    let charm_build = parse_build(charm_xml).unwrap();
    let charm_diag = diagnose(&charm_build, data, &DataOrchestratorOptions::default()).unwrap();
    let charm_ledger = pobr_build::usage::line_usage(&charm_diag, &charm_build, data);
    let over_limit_row = line(&charm_ledger, "flask.charm2", "Cannot be Stunned");
    assert_eq!(
        over_limit_row.status,
        LineStatus::Inactive,
        "{over_limit_row:?}"
    );
    assert!(
        over_limit_row.modifiers[0].read_gate.is_some(),
        "over-limit charm line with consumed modifier should carry utility read_gate: {over_limit_row:?}"
    );
    let over_limit_no_effect = line(&charm_ledger, "flask.charm2", "Cannot be Knocked Back");
    assert_eq!(
        over_limit_no_effect.status,
        LineStatus::NoEffect,
        "NO_OUTPUT_NAMES inside an unadmitted charm must stay NoEffect, not Inactive: {over_limit_no_effect:?}"
    );

    // 2. Build-derived MultiplierThreshold / PerStat / PercentStat gates, Heatshiver ChillEffect
    //    config gate, KnockbackImmune NoEffect, Runic Meridians & Guided Freezing Shrine Applied,
    //    and Headhunter stolen-modifiers Unmodelled.
    let lines = [
        "12% increased Maximum Mana if you have at least 4 Blue Support Gems Socketed",
        "Attacks gain added Physical damage equal to 15% of their Life Cost",
        "Gain 1% of Cold damage as Extra Fire damage per 1% Chill Magnitude on enemy",
        "Cannot be Knocked Back",
        "• 2 Body Armour sockets",
        "Grants effect of Guided Freezing Shrine",
        "When you Kill a Rare monster, you gain its Modifiers for 60 seconds",
    ];
    let off = ledger(data, &["Adds 1 to 1 Cold Damage to Spells"], &lines);

    let blue_row = line(&off, "item.amulet.explicit", lines[0]);
    assert_eq!(blue_row.status, LineStatus::Inactive, "{blue_row:?}");
    assert!(blue_row.modifiers[0].read_gate.is_some(), "{blue_row:?}");
    assert_eq!(
        blue_row.modifiers[0]
            .read_gate
            .as_ref()
            .and_then(|g| g.config_option.as_deref()),
        None
    );

    let life_cost_row = line(&off, "item.amulet.explicit", lines[1]);
    assert_eq!(
        life_cost_row.status,
        LineStatus::Inactive,
        "{life_cost_row:?}"
    );
    // Fireball is a Spell, so Attack flag mismatch or LifeCost == 0 gates it out of dropped.

    let heat_row = line(&off, "item.amulet.explicit", lines[2]);
    assert_eq!(heat_row.status, LineStatus::Inactive, "{heat_row:?}");
    assert_eq!(
        heat_row.modifiers[0]
            .read_gate
            .as_ref()
            .and_then(|g| g.config_option.as_deref()),
        Some("conditionEnemyChilledEffect"),
        "{heat_row:?}"
    );
    assert!(
        !off.multipliers
            .iter()
            .any(|entry| entry.multiplier == "ChillEffect"),
        "ChillEffect is a PassMultiplier and must not be reported as unprovided: {:?}",
        off.multipliers
    );

    let kb_row = line(&off, "item.amulet.explicit", lines[3]);
    assert_eq!(kb_row.status, LineStatus::NoEffect, "{kb_row:?}");

    let sockets_row = line(&off, "item.amulet.explicit", lines[4]);
    assert_eq!(sockets_row.status, LineStatus::Applied, "{sockets_row:?}");

    let shrine_row = line(&off, "item.amulet.explicit", lines[5]);
    assert_eq!(shrine_row.status, LineStatus::Applied, "{shrine_row:?}");

    let unmodelled_row = line(&off, "item.amulet.explicit", lines[6]);
    assert_eq!(
        unmodelled_row.status,
        LineStatus::Unmodelled,
        "{unmodelled_row:?}"
    );

    // 3. PercentStat LifeCost on an Attack with 0 LifeCost gets a build-derived state read_gate.
    let attack_xml = r#"<PathOfBuilding2>
<Build level="80" className="Ranger" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="IceShotPlayer" level="20" enabled="true"/></Skill></Skills>
<Items activeItemSet="1"><Item id="1">Rarity: RARE
Test Bow
Heavy Bow
Implicits: 0
</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items>
</PathOfBuilding2>"#;
    let attack_build = parse_build(attack_xml).unwrap();
    let attack_opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![lines[1].into()],
        ..Default::default()
    };
    let attack_diag = diagnose(&attack_build, data, &attack_opts).unwrap();
    let attack_ledger = pobr_build::usage::line_usage(&attack_diag, &attack_build, data);
    let karui_row = attack_ledger
        .lines
        .iter()
        .find(|row| row.text.as_deref() == Some(lines[1]))
        .unwrap();
    assert_eq!(karui_row.status, LineStatus::Inactive, "{karui_row:?}");
    assert!(
        karui_row.modifiers.iter().all(|m| m.read_gate.is_some()),
        "zero LifeCost PercentStat should carry build-derived state read_gate: {karui_row:?}"
    );
}

#[test]
fn orchestration_conditions_zero_multipliers_decay_gem_reach_and_gated_slots_in_ledger() {
    use pobr_build::{Build, CharacterIdentity, SocketGroup};
    use pobr_data::item::EquipmentSlot;
    use pobr_item::calculation::parse_pob_xml_item;

    let data = data();
    let parse_item = |raw: &str| parse_pob_xml_item(raw).unwrap();

    // 1. M16: InvocationSkill / CreatesBuriedBlades / GemCorrupted are registered
    // OrchestrationConditions so non-Invocation builds do not emit false unset_conditions.
    let build = parse_build(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true"><Gem skillId="FireballPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#)
    .unwrap();
    let opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "Invocated Skills deal 20% increased Damage".into(),
            "+10 to maximum Life for each Corrupted Item Equipped".into(),
            "+10 to maximum Life for each Uncorrupted Item Equipped".into(),
            "10% increased Damage for each Herald affecting you".into(),
            "+10 to maximum Life per socketed Grand Spectrum".into(),
            "+10% to Fire and Cold Resistances per Equipped Item with a Lightning Resistance Modifier".into(),
        ],
        ..Default::default()
    };
    let diag = diagnose(&build, data, &opts).unwrap();
    assert!(
        !diag
            .unset_conditions
            .iter()
            .any(|c| c.condition == "InvocationSkill"),
        "InvocationSkill must be recognized as an OrchestrationCondition: {:?}",
        diag.unset_conditions
    );
    let ledger = pobr_build::usage::line_usage(&diag, &build, data);
    // All 5 zero-count build-derived multipliers must be state-gated (`read_gate: Some`),
    // never misfiled as unprovided/dropped modifiers.
    for text in [
        "+10 to maximum Life for each Corrupted Item Equipped",
        "+10 to maximum Life for each Uncorrupted Item Equipped",
        "10% increased Damage for each Herald affecting you",
        "+10 to maximum Life per socketed Grand Spectrum",
        "+10% to Fire and Cold Resistances per Equipped Item with a Lightning Resistance Modifier",
    ] {
        let row = ledger
            .lines
            .iter()
            .find(|r| r.text.as_deref() == Some(text))
            .unwrap_or_else(|| panic!("missing ledger row for {text}"));
        assert_eq!(row.status, LineStatus::Inactive, "{text}: {row:?}");
        assert!(
            row.modifiers.iter().all(|m| m.read_gate.is_some()),
            "zero-count build multiplier must carry state read_gate for {text}: {row:?}"
        );
    }

    // Also check a per-slot attribute requirement stat at 0 (boots have no Str requirement).
    let req_line = "Gain Armour equal to 100% of total Strength Requirements of Equipped Boots, Gloves and Helmet";
    let req_diag = diagnose(
        &build,
        data,
        &DataOrchestratorOptions {
            extra_modifier_texts: vec![req_line.into()],
            ..Default::default()
        },
    )
    .unwrap();
    let req_ledger = pobr_build::usage::line_usage(&req_diag, &build, data);
    let req_row = req_ledger
        .lines
        .iter()
        .find(|r| r.text.as_deref() == Some(req_line))
        .expect("per-slot StrRequirementsOn line");
    assert_eq!(req_row.status, LineStatus::Inactive, "{req_row:?}");
    assert!(
        req_row.modifiers.iter().all(|m| m.read_gate.is_some()),
        "zero StrRequirementsOn* PercentStat must carry state read_gate: {req_row:?}"
    );

    // 2. M17.2: DecayInflictedPerSecond appears in line-level UsageLine::used_in.
    let mut decay_build = parse_build(r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="1"><Gem skillId="ContagionPlayer" level="20" statSetIndex="1"/></Skill></Skills>
</PathOfBuilding2>"#)
    .unwrap();
    decay_build
        .tree
        .allocated_nodes
        .push(pobr_data::passive_tree::NodeId(56176));
    let decay_diag = diagnose(&decay_build, data, &Default::default()).unwrap();
    let decay_ledger = pobr_build::usage::line_usage(&decay_diag, &decay_build, data);
    let decay_row = decay_ledger
        .lines
        .iter()
        .find(|r| r.source_id.as_deref() == Some("node.56176"))
        .expect("Decay passive row");
    assert!(
        decay_row.used_in.contains(&"DecayInflictedPerSecond"),
        "line-level used_in must include DecayInflictedPerSecond: {decay_row:?}"
    );

    // 3. M17.3: gem_bonus_reach ignores disabled gems, includes support gems for
    // Quality (not Level), and includes item-granted skills.
    let mut reach_xml = parse_build(
        r#"<PathOfBuilding2>
<Build level="80" className="Witch" mainSocketGroup="1"/>
<Skills><Skill enabled="true">
  <Gem skillId="FireballPlayer" level="20" enabled="false"/>
  <Gem skillId="SupportRapidCastingPlayer" level="1" enabled="true"/>
</Skill></Skills>
<Items activeItemSet="1">
  <Item id="1">Rarity: RARE
Cold Wand
Withered Wand
Implicits: 0
Grants Skill: Level 10 Freezing Shards</Item>
  <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
</Items>
</PathOfBuilding2>"#,
    )
    .unwrap();
    let reach_opts = DataOrchestratorOptions {
        extra_modifier_texts: vec![
            "+1 to Level of all Fire Skills".into(),
            "+1 to Level of all Cold Skills".into(),
            "+10% to Quality of all Skills".into(),
        ],
        ..Default::default()
    };
    let reach_diag = diagnose(&reach_xml, data, &reach_opts).unwrap();
    let reach_ledger = pobr_build::usage::line_usage(&reach_diag, &reach_xml, data);
    // Disabled FireballPlayer must NOT count for Fire level bonus.
    let fire_lvl = reach_ledger
        .lines
        .iter()
        .find(|r| r.text.as_deref() == Some("+1 to Level of all Fire Skills"))
        .unwrap();
    assert_eq!(fire_lvl.status, LineStatus::Unread, "{fire_lvl:?}");
    // Item-granted Freezing Shards (Cold) MUST count for Cold level bonus.
    let cold_lvl = reach_ledger
        .lines
        .iter()
        .find(|r| r.text.as_deref() == Some("+1 to Level of all Cold Skills"))
        .unwrap();
    assert_eq!(cold_lvl.status, LineStatus::Outside, "{cold_lvl:?}");
    // Support gem (SupportRapidCastingPlayer) MUST count for Quality bonus.
    let qual_row = reach_ledger
        .lines
        .iter()
        .find(|r| r.text.as_deref() == Some("+10% to Quality of all Skills"))
        .unwrap();
    assert_eq!(qual_row.status, LineStatus::Outside, "{qual_row:?}");
    assert!(
        qual_row
            .reason
            .as_deref()
            .is_some_and(|r| r.contains("SupportRapidCastingPlayer")),
        "Quality bonus reach should include enabled support gems: {qual_row:?}"
    );

    // 4. M17.3: Gated Ring3 and Talisman+Sceptre Weapon2 appear as LeftOut (Inactive).
    reach_xml = reach_xml
        .set_item(
            EquipmentSlot::Ring3,
            parse_item(
                "Rarity: RARE\nLocked Ring\nSapphire Ring\nImplicits: 0\n+42 to maximum Life",
            ),
        )
        .set_item(
            EquipmentSlot::Weapon1,
            parse_item("Rarity: NORMAL\nChangeling Talisman\nImplicits: 0"),
        )
        .set_item(
            EquipmentSlot::Weapon2,
            parse_item(
                "Rarity: RARE\nLocked Sceptre\nRattling Sceptre\nImplicits: 0\n+55 to Spirit",
            ),
        );
    let gated_diag = diagnose(&reach_xml, data, &Default::default()).unwrap();
    let gated_ledger = pobr_build::usage::line_usage(&gated_diag, &reach_xml, data);
    let ring3_row = line(&gated_ledger, "item.ring3.explicit", "+42 to maximum Life");
    assert_eq!(ring3_row.status, LineStatus::Inactive, "{ring3_row:?}");
    assert!(
        ring3_row
            .reason
            .as_deref()
            .is_some_and(|r| r.contains("ring slot")),
        "{ring3_row:?}"
    );
    let w2_row = line(&gated_ledger, "item.weapon2.explicit", "+55 to Spirit");
    assert_eq!(w2_row.status, LineStatus::Inactive, "{w2_row:?}");
    assert!(
        w2_row
            .reason
            .as_deref()
            .is_some_and(|r| r.contains("Lord of the Wilds")),
        "{w2_row:?}"
    );

    // 5. S6 #3: Thrilling Chase (node 23508) on a non-SpiralVolley skill is LeftOut, not Unparsed.
    let mut chase_build = parse_build(r#"<PathOfBuilding2>
<Build level="80" className="Ranger" mainSocketGroup="1"/>
<Tree activeSpec="1"><Spec treeVersion="1_0" nodes="23508"/></Tree>
<Skills><Skill enabled="true"><Gem skillId="IceShotPlayer" level="20" enabled="true"/></Skill></Skills>
</PathOfBuilding2>"#)
    .unwrap();
    let chase_diag = diagnose(&chase_build, data, &Default::default()).unwrap();
    assert!(
        !chase_diag
            .unparsed_lines
            .iter()
            .any(|l| l.contains("Frenzy Charges")),
        "Thrilling Chase on non-SpiralVolley must not be Unparsed: {:?}",
        chase_diag.unparsed_lines
    );
    let chase_ledger = pobr_build::usage::line_usage(&chase_diag, &chase_build, data);
    let chase_row = chase_ledger
        .lines
        .iter()
        .find(|r| r.source_id.as_deref() == Some("node.23508"))
        .expect("Thrilling Chase ledger row");
    assert_eq!(chase_row.status, LineStatus::Inactive, "{chase_row:?}");

    // 6. S6 #5: resolve_tree_granted_skills disables a Tree:<node> group when
    // that node is replaced by a Timeless jewel.
    let mut timeless_data = data.clone();
    let socket_id = 900_001u32;
    let notable_id = 900_002u32;
    let mut socket_node = timeless_data
        .passive_nodes
        .values()
        .find(|n| {
            n.kind == pobr_data::catalog::PassiveNodeKind::JewelSocket && n.ascendancy_id.is_none()
        })
        .unwrap()
        .clone();
    socket_node.skill = socket_id;
    socket_node.id = "test_timeless_socket".into();
    socket_node.x = Some(0.0);
    socket_node.y = Some(0.0);
    let mut notable_node = timeless_data
        .passive_nodes
        .values()
        .find(|n| {
            n.kind == pobr_data::catalog::PassiveNodeKind::Notable && n.ascendancy_id.is_none()
        })
        .unwrap()
        .clone();
    notable_node.skill = notable_id;
    notable_node.id = "test_timeless_notable".into();
    notable_node.name = Some("Replaced Notable".into());
    notable_node.stats = vec!["+10 to Strength".into()];
    notable_node.x = Some(50.0);
    notable_node.y = Some(0.0);
    timeless_data.passive_nodes.insert(socket_id, socket_node);
    timeless_data.passive_nodes.insert(notable_id, notable_node);
    let timeless_text = "Rarity: UNIQUE\nUndying Hate\nTimeless Jewel\nImplicits: 0\nGlorifying the defilement of 8000 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals\nHistoric";
    let timeless_item = parse_item(timeless_text);
    let radius = pobr_build::radius_jewel_from_text(socket_id, timeless_text).unwrap();
    chase_build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Ranger".into(),
            ..CharacterIdentity::default()
        })
        .add_socket_group(
            SocketGroup::new()
                .with_source(format!("Tree:{notable_id}"))
                .with_gem_skill("FireballPlayer", 1),
        );
    chase_build.tree.allocated_nodes = vec![
        pobr_data::passive_tree::NodeId(socket_id),
        pobr_data::passive_tree::NodeId(notable_id),
    ];
    chase_build.jewels.push((
        pobr_build::build::JewelSocket::Node(socket_id),
        timeless_item,
    ));
    chase_build.radius_jewels.push(radius);
    let timeless_diag = diagnose(&chase_build, &timeless_data, &Default::default()).unwrap();
    assert!(
        timeless_diag.skills.is_empty(),
        "Tree-granted skill on a Timeless-replaced node must be disabled: {:?}",
        timeless_diag.skills
    );
}
