//! End-to-end tests for Pale Sovereign's Demand Affinity jewels, item modifier
//! tag matching, sequential bonus unlocks, gem-level wiring, breakdown
//! provenance, and Affinity-introduced calc/config mechanics.

use pobr_build::breakdown::stat_breakdown;
use pobr_build::build::JewelSocket;
use pobr_build::usage::{LineStatus, line_usage};
use pobr_build::{
    Build, CharacterIdentity, DataOrchestratorOptions, SocketGroup, WeaponSet,
    calculate_with_data_session, diagnose, display_value,
};
use pobr_data::item::{EquipmentSlot, Item};
use pobr_data::prelude::ModType;
use pobr_item::calculation::parse_pob_xml_item;
use pobr_rules::parse::mod_parser::parse_mod_engine;
use pobr_rules::rules::config_interpreter::ConfigInputValue;
use pobr_rules::rules::stat_map_engine::{MappedItem, MappedOutcome, map_stat};
use pobr_rules::session::CompletedCalculationSession;

use crate::test_data as data;

fn parse_item(raw: &str) -> Item {
    parse_pob_xml_item(raw)
        .unwrap_or_else(|err| panic!("failed to parse item text:\n{raw}\n{err:?}"))
}

fn pale_sovereign(grants: &[&str]) -> Item {
    let mut lines = vec![
        "Rarity: UNIQUE",
        "Pale Sovereign's Demand",
        "Diamond",
        "Limited to: 1",
        "Implicits: 0",
    ];
    lines.extend_from_slice(grants);
    parse_item(&lines.join("\n"))
}

fn base_attack_build() -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Warrior".to_string(),
            ..CharacterIdentity::default()
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("SunderPlayer", 20))
        .set_item(
            EquipmentSlot::Weapon1,
            parse_item(
                "Rarity: NORMAL\n\
                 Felled Greatclub\n\
                 Implicits: 0",
            ),
        )
}

fn base_cold_spell_build() -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Sorceress".to_string(),
            ..CharacterIdentity::default()
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("IceNovaPlayer", 20))
}

fn with_config_bool(mut build: Build, key: &str, value: bool) -> Build {
    build
        .config
        .raw_inputs
        .values
        .insert(key.to_string(), ConfigInputValue::Bool(value));
    build
}

fn with_config_num(mut build: Build, key: &str, value: f64) -> Build {
    build
        .config
        .raw_inputs
        .values
        .insert(key.to_string(), ConfigInputValue::Number(value));
    build
}

fn with_test_ring(build: Build, mods: &[&str]) -> Build {
    let mut lines = vec!["Rarity: RARE", "Test Ring", "Gold Ring", "Implicits: 0"];
    lines.extend_from_slice(mods);
    build.set_item(EquipmentSlot::Ring1, parse_item(&lines.join("\n")))
}

fn calc(build: &Build) -> CompletedCalculationSession {
    calculate_with_data_session(
        build,
        data(),
        &DataOrchestratorOptions {
            mode_effective: true,
            ..DataOrchestratorOptions::default()
        },
    )
    .expect("calculate_with_data_session")
}

fn calc_opts(build: &Build, opts: &DataOrchestratorOptions) -> CompletedCalculationSession {
    calculate_with_data_session(build, data(), opts).expect("calculate_with_data_session")
}

fn inc_sum(session: &CompletedCalculationSession, name: &str) -> f64 {
    session
        .env()
        .player
        .mod_db
        .sum_by_name(ModType::Inc, session.config(), &[name])
}

#[test]
fn all_affinity_bonus_lines_parse_without_unparsed() {
    let d = data();
    let parser = d
        .parser_rules
        .as_deref()
        .expect("compiled parser rules loaded");
    assert!(
        d.affinities.len() >= 97,
        "expected all 97 affinities loaded from base/jewel_tables.json, got {}",
        d.affinities.len()
    );
    let stat_map = d
        .stat_map_catalog
        .as_deref()
        .expect("skill stat map catalog loaded");
    let mut unparsed = Vec::new();
    let mut checked = 0usize;
    for entry in d.affinities.values() {
        for bonus in &entry.bonuses {
            checked += 1;
            let Some(text) = bonus.text.as_deref() else {
                // When client item/passive CSD omits a stat (e.g. `hits_ignore_enemy_fire_resistance`
                // on Greater Molten Affinity in 1.0.0.4.3), verify the runtime fallback chain
                // (`skill_stats` first, then `skill_stat_map`) resolves it.
                let mapped = pobr_rules::rules::skill_stats::skill_modifiers(
                    &bonus.stat_id,
                    f64::from(bonus.value),
                )
                .is_some_and(|mods| !mods.is_empty())
                    || matches!(
                        map_stat(stat_map, "", None, &bonus.stat_id, f64::from(bonus.value)),
                        MappedOutcome::Mapped(ref items)
                            if items.iter().any(|it| matches!(it, MappedItem::Modifier(_)))
                    );
                if !mapped {
                    unparsed.push((
                        entry.id.clone(),
                        bonus.stat_id.clone(),
                        "<missing CSD text>".to_string(),
                        None,
                    ));
                }
                continue;
            };
            // Gem-level bonuses are settled by `skill::resolve::gem_property_bonuses`
            // before modifier parsing.
            if pobr_rules::skill_env::parse_gem_property_bonus(text).is_some() {
                continue;
            }
            let outcome = parse_mod_engine(text, parser);
            if !outcome.is_complete() {
                unparsed.push((
                    entry.id.clone(),
                    bonus.stat_id.clone(),
                    text.to_string(),
                    outcome.unparsed,
                ));
            }
        }
    }
    assert!(
        checked >= 485,
        "expected 485 affinity bonus slots, got {checked}"
    );
    assert!(
        unparsed.is_empty(),
        "found {} unparsed/partial affinity bonus lines: {unparsed:#?}",
        unparsed.len()
    );
    // Regression guard: both signs of `combo_falloff_speed_+%` must parse cleanly as unmodelled.
    for line in [
        "Skills lose Combo 20% faster",
        "Skills lose Combo 20% slower",
    ] {
        let outcome = parse_mod_engine(line, parser);
        assert!(
            outcome.is_complete(),
            "expected `{line}` to parse cleanly, unparsed={:?}",
            outcome.unparsed
        );
    }
}

#[test]
fn affinity_sequential_unlock_no_double_count_breakdown_and_basis_toggle() {
    let d = data();
    let opts = DataOrchestratorOptions::default();

    // 0 physical items -> Lesser Impact Affinity unlocks 0/3 bonuses.
    let mut build0 = base_attack_build();
    build0.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Lesser Impact Affinity"]),
    ));
    let diag0 = diagnose(&build0, d, &opts).expect("diagnose build0");
    let usage0 = line_usage(&diag0, &build0, d);
    let grant_line = usage0
        .lines
        .iter()
        .find(|l| l.text.as_deref() == Some("Grants Lesser Impact Affinity"))
        .expect("affinity grant line in line_usage");
    assert_eq!(grant_line.status, LineStatus::Inactive);

    // 1 item with TWO physical modifiers still counts as 1 item -> unlocks only #1/3
    // ("12% increased Global Physical Damage"), NOT #2 ("20% increased Stun Buildup").
    let mut build1 = build0.clone().set_item(
        EquipmentSlot::Ring1,
        parse_item(
            "Rarity: RARE\n\
             Test Ring\n\
             Ruby Ring\n\
             Implicits: 0\n\
             Adds 10 to 20 Physical Damage to Attacks\n\
             10% increased Physical Damage",
        ),
    );
    let s1 = calc(&build1);
    let s0 = calc(&build0);
    assert!(
        s1.output().dps > s0.output().dps,
        "bonus #1 (12% increased Global Physical Damage) should raise DPS with 1 physical item (s0={}, s1={}, unsup={:?})",
        s0.output().dps,
        s1.output().dps,
        s1.unsupported_modifier_texts(),
    );
    assert_eq!(
        inc_sum(&s1, "EnemyHeavyStunBuildup"),
        0.0,
        "a single item with two physical mods must not count twice to unlock bonus #2"
    );

    // Add 2 more distinct physical items (total 3) -> unlocks #1, #2, #3.
    build1 = build1
        .set_item(
            EquipmentSlot::Ring2,
            parse_item(
                "Rarity: RARE\n\
                 Test Ring Two\n\
                 Sapphire Ring\n\
                 Implicits: 0\n\
                 Adds 8 to 14 Physical Damage to Attacks",
            ),
        )
        .set_item(
            EquipmentSlot::Gloves,
            parse_item(
                "Rarity: RARE\n\
                 Test Gloves\n\
                 Suede Bracers\n\
                 Implicits: 0\n\
                 Adds 6 to 11 Physical Damage to Attacks",
            ),
        );
    let s3 = calc(&build1);
    assert!(
        (inc_sum(&s3, "EnemyHeavyStunBuildup") - 20.0).abs() < 1e-6,
        "3 physical items should unlock bonus #2 (20% increased Stun Buildup), got {}",
        inc_sum(&s3, "EnemyHeavyStunBuildup")
    );

    // Breakdown provenance includes affinity name, tag count, and bonus slot.
    let bd = stat_breakdown(&s3, "PhysicalDamage").expect("PhysicalDamage breakdown");
    assert!(
        bd.mods.iter().any(|m| {
            m.source_text.as_deref().is_some_and(|s| {
                s.contains("Lesser Impact Affinity")
                    && s.contains("physical 3")
                    && s.contains("#1/3")
            })
        }),
        "expected affinity provenance in PhysicalDamage breakdown, got: {:#?}",
        bd.mods
    );

    // Disabling affinities via DataOrchestratorOptions removes all affinity bonuses.
    let no_aff = calc_opts(
        &build1,
        &DataOrchestratorOptions {
            affinities: false,
            ..DataOrchestratorOptions::default()
        },
    );
    assert_eq!(inc_sum(&no_aff, "PhysicalDamage"), 0.0);
    assert_eq!(inc_sum(&no_aff, "EnemyHeavyStunBuildup"), 0.0);
}

#[test]
fn affinity_exclusions_inclusions_kalandra_and_desecrated_no_ambiguity() {
    let d = data();
    let opts = DataOrchestratorOptions::default();

    // Exclusions: {rune}, {enchant} Allocates, Flask, inactive weapon set, Coin1.
    let mut excluded = base_attack_build();
    excluded.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Lesser Glacial Affinity"]),
    ));
    excluded = excluded
        .set_item(
            EquipmentSlot::Helmet,
            parse_item(
                "Rarity: RARE\n\
                 Rune Helm\n\
                 Iron Crown\n\
                 Implicits: 0\n\
                 {rune}+12% to Cold Resistance",
            ),
        )
        .set_item(
            EquipmentSlot::Amulet,
            parse_item(
                "Rarity: RARE\n\
                 Anoint Amulet\n\
                 Amber Amulet\n\
                 Implicits: 0\n\
                 {enchant}Allocates Thin Ice",
            ),
        )
        .set_item(
            EquipmentSlot::Coin1,
            parse_item(
                "Rarity: MAGIC\n\
                 Cold Coin\n\
                 Prospero's Coin\n\
                 Implicits: 0\n\
                 +15% to Cold Resistance",
            ),
        );
    excluded
        .inactive_weapons
        .entry(WeaponSet::Second)
        .or_default()
        .insert(
            EquipmentSlot::Weapon1,
            parse_item(
                "Rarity: RARE\n\
                 Off Set Hammer\n\
                 Felled Greatclub\n\
                 Implicits: 0\n\
                 Adds 20 to 40 Cold Damage",
            ),
        );
    excluded.utility_slots.push((
        "Flask 1".to_string(),
        parse_item(
            "Rarity: MAGIC\n\
             Ultimate Life Flask\n\
             Implicits: 0\n\
             +15% to Cold Resistance",
        ),
    ));

    let diag_ex = diagnose(&excluded, d, &opts).expect("diagnose excluded");
    let usage_ex = line_usage(&diag_ex, &excluded, d);
    let grant_ex = usage_ex
        .lines
        .iter()
        .find(|l| l.text.as_deref() == Some("Grants Lesser Glacial Affinity"))
        .expect("grant line");
    assert_eq!(
        grant_ex.status,
        LineStatus::Inactive,
        "runes, enchants, inactive weapon sets, coins, and flasks must not count toward Affinity"
    );

    // Inclusions: base implicit (Sapphire Ring has cold implicit), Kalandra's Touch reflects
    // opposite ring (Sapphire Ring + Kalandra's Touch = 2 cold items), and {desecrated}
    // normal ring prefix ("40% increased Lightning Damage") resolves cleanly with zero
    // false `ailment` ambiguity.
    let mut included = base_attack_build();
    included.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&[
            "Grants Lesser Glacial Affinity",
            "Grants Lesser Wasting Affinity",
        ]),
    ));
    included = included
        .set_item(
            EquipmentSlot::Ring1,
            parse_item(
                "Rarity: UNIQUE\n\
                 Kalandra's Touch\n\
                 Ring\n\
                 Implicits: 0\n\
                 Reflects opposite Ring\n\
                 Mirrored",
            ),
        )
        .set_item(
            EquipmentSlot::Ring2,
            parse_item(
                "Rarity: RARE\n\
                 Frost Band\n\
                 Sapphire Ring\n\
                 Implicits: 1\n\
                 +25% to Cold Resistance\n\
                 {desecrated}40% increased Lightning Damage",
            ),
        );
    let diag_inc = diagnose(&included, d, &opts).expect("diagnose included");
    assert!(
        !diag_inc
            .session
            .unsupported_modifier_texts()
            .iter()
            .any(|m| m.contains("Affinity") || m.contains("ambiguous")),
        "desecrated normal ring affix must not trigger affinity ambiguity: {:?}",
        diag_inc.session.unsupported_modifier_texts()
    );
    let usage_inc = line_usage(&diag_inc, &included, d);
    // Lesser Glacial Affinity bonuses: #1 = +12% Cold Res, #2 = 10% increased Cold Damage.
    // Ring2 (Sapphire Ring implicit) + Ring1 (Kalandra's Touch) = 2 cold items -> both #1 and #2 active!
    let active_cold_bonuses: Vec<&str> = usage_inc
        .lines
        .iter()
        .filter(|l| {
            l.source_id.as_deref() == Some("jewel.1")
                && l.text.as_deref() != Some("Grants Lesser Glacial Affinity")
                && l.text.as_deref() != Some("Grants Lesser Wasting Affinity")
        })
        .filter_map(|l| l.text.as_deref())
        .collect();
    assert_eq!(
        active_cold_bonuses.len(),
        2,
        "Sapphire Ring + Kalandra's Touch should unlock 2/3 Lesser Glacial Affinity bonuses, got: {active_cold_bonuses:?}"
    );
    assert!(
        active_cold_bonuses.contains(&"+12% to Cold Resistance"),
        "{active_cold_bonuses:?}"
    );
    assert!(
        active_cold_bonuses.contains(&"10% increased Cold Damage"),
        "{active_cold_bonuses:?}"
    );
}

#[test]
fn affinity_greater_gem_level_bonus_raises_skill_level() {
    let d = data();
    let opts = DataOrchestratorOptions::default();
    // Greater Glacial Affinity has 7 bonuses; bonus #7 is "+1 to Level of all Cold Skills".
    let cold_ring = || {
        parse_item(
            "Rarity: RARE\n\
             Cold Band\n\
             Sapphire Ring\n\
             Implicits: 1\n\
             +25% to Cold Resistance",
        )
    };
    let cold_armour = |name: &str, base: &str| {
        parse_item(&format!(
            "Rarity: RARE\n{name}\n{base}\nImplicits: 0\n+25% to Cold Resistance"
        ))
    };

    let mut build6 = base_cold_spell_build();
    build6.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Greater Glacial Affinity"]),
    ));
    build6 = build6
        .set_item(EquipmentSlot::Ring1, cold_ring())
        .set_item(EquipmentSlot::Ring2, cold_ring())
        .set_item(
            EquipmentSlot::Helmet,
            cold_armour("Cold Helm", "Iron Crown"),
        )
        .set_item(
            EquipmentSlot::BodyArmour,
            cold_armour("Cold Vest", "Tattered Robe"),
        )
        .set_item(
            EquipmentSlot::Gloves,
            cold_armour("Cold Gloves", "Suede Bracers"),
        )
        .set_item(
            EquipmentSlot::Boots,
            cold_armour("Cold Boots", "Rough Greaves"),
        );

    // 7th cold item on Belt unlocks bonus #7 (+1 to Level of all Cold Skills).
    let build7 = build6.clone().set_item(
        EquipmentSlot::Belt,
        cold_armour("Cold Belt", "Rawhide Belt"),
    );

    let s6 = calc(&build6);
    let diag7 = diagnose(&build7, d, &opts).expect("diagnose build7");
    let level6 = display_value(s6.output(), "GemLevel");
    let level7 = display_value(diag7.session.output(), "GemLevel");

    assert_eq!(
        level7 - level6,
        1.0,
        "7th cold item must unlock Greater Glacial Affinity #7 (+1 to Level of all Cold Skills): level6={level6}, level7={level7}"
    );
    assert!(
        diag7.session.output().dps > s6.output().dps,
        "Cold skill DPS must rise with +1 gem level from Greater Glacial Affinity"
    );
    let usage7 = line_usage(&diag7, &build7, d);
    let gem_bonus_line = usage7
        .lines
        .iter()
        .find(|l| l.text.as_deref() == Some("+1 to Level of all Cold Skills"))
        .expect("+1 to Level of all Cold Skills in line_usage");
    assert_eq!(gem_bonus_line.status, LineStatus::Outside);
}

#[test]
fn affinity_calc_and_config_mechanics_work_end_to_end() {
    // 1. Physical Energy Shield Recoup + Armour-to-Elemental per res below 50% + Periodic Guard.
    let def_build = base_attack_build().set_item(
        EquipmentSlot::BodyArmour,
        parse_item(
            "Rarity: RARE\n\
             Iron Plate\n\
             Full Plate\n\
             Armour: 1000\n\
             Implicits: 0\n\
             10% of Physical Damage taken Recouped as Energy Shield\n\
             20% of Armour also applies to Elemental Damage for each of your Elemental Resistances which is below 50%\n\
             Gain 6% of the total Armour on your Equipped Items as Guard for 8 seconds every 8 seconds",
        ),
    );
    let s_def = calc(&def_build);
    assert_eq!(s_def.base_sum("PhysicalEnergyShieldRecoup"), 10.0);
    assert!(
        s_def.output().es_recoup_rate > 0.0,
        "PhysicalEnergyShieldRecoup must feed ES recoup rate"
    );
    assert_eq!(
        s_def.base_sum("ArmourAppliesToElementalDamageTakenPerResBelow50"),
        20.0
    );
    let plain_armour = base_attack_build().set_item(
        EquipmentSlot::BodyArmour,
        parse_item(
            "Rarity: RARE\n\
             Iron Plate\n\
             Full Plate\n\
             Armour: 1000\n\
             Implicits: 0",
        ),
    );
    let s_plain = calc(&plain_armour);
    assert!(
        s_def.output().fire_max_hit > s_plain.output().fire_max_hit,
        "Armour-to-elemental per res<50% and PeriodicGuard must increase Fire Max Hit ({} vs {})",
        s_def.output().fire_max_hit,
        s_plain.output().fire_max_hit
    );

    // 2. AllEquippedArmourGrantEnergyShield & AllEquippedArmourGrantEvasion predicates.
    let mut es_only = base_attack_build().set_item(
        EquipmentSlot::BodyArmour,
        parse_item(
            "Rarity: RARE\n\
             Silk Vest\n\
             Tattered Robe\n\
             Energy Shield: 200\n\
             Implicits: 0\n\
             -0.3 seconds to Energy Shield Recharge delay if all Equipped Armour Items grant Energy Shield",
        ),
    );
    let s_es_only = calc(&es_only);
    assert!(
        (display_value(s_es_only.output(), "EsRechargeDelay") - 3.7).abs() < 1e-6,
        "EsRechargeDelay should drop from 4.0 to 3.7 when all equipped armour items grant ES, got {}",
        display_value(s_es_only.output(), "EsRechargeDelay")
    );
    es_only = es_only.set_item(
        EquipmentSlot::Helmet,
        parse_item(
            "Rarity: RARE\n\
             Steel Helm\n\
             Brimmed Helm\n\
             Armour: 100\n\
             Implicits: 0",
        ),
    );
    let s_mixed = calc(&es_only);
    assert!(
        (display_value(s_mixed.output(), "EsRechargeDelay") - 4.0).abs() < 1e-6,
        "EsRechargeDelay must stay 4.0 when one equipped armour item grants no ES, got {}",
        display_value(s_mixed.output(), "EsRechargeDelay")
    );

    let eva_only = base_attack_build().set_item(
        EquipmentSlot::Gloves,
        parse_item(
            "Rarity: RARE\n\
             Wind Gloves\n\
             Suede Bracers\n\
             Implicits: 0\n\
             5% increased Movement Speed if all Equipped Armour Items grant Evasion Rating",
        ),
    );
    let eva_mixed = eva_only.clone().set_item(
        EquipmentSlot::Boots,
        parse_item(
            "Rarity: RARE\n\
             Iron Boots\n\
             Rough Greaves\n\
             Implicits: 0",
        ),
    );
    assert!(
        calc(&eva_only).output().limit_views.movement_speed_mod
            > calc(&eva_mixed).output().limit_views.movement_speed_mod,
        "AllEquippedArmourGrantEvasion must apply only when every equipped armour item grants Evasion"
    );

    // 3. You count as on Full Life while you are on Low Life.
    let full_on_low = with_test_ring(
        base_attack_build(),
        &[
            "You count as on Full Life while you are on Low Life",
            "50% increased Damage while on Full Life",
        ],
    );
    let s_low_off = calc(&full_on_low);
    let s_low_on = calc(&with_config_bool(full_on_low, "conditionLowLife", true));
    assert!(
        s_low_on.output().dps > s_low_off.output().dps,
        "Low Life with 'count as on Full Life while on Low Life' must activate Full Life damage (off={}, on={}, conds_on={:?}, unsup={:?})",
        s_low_off.output().dps,
        s_low_on.output().dps,
        s_low_on.config().conditions,
        s_low_on.unsupported_modifier_texts(),
    );

    // 4. Permanent Damage Taken per second Chilled (2%/s capped at 10% = 5s).
    let chill_hist = with_test_ring(
        base_attack_build(),
        &[
            "Enemies permanently take 2% increased Damage for each second they've ever been Chilled by you, up to a maximum of 10%",
        ],
    );
    let s_ch0 = calc(&chill_hist);
    let s_ch3 = calc(&with_config_num(
        chill_hist.clone(),
        "multiplierEnemyChilledByYouSeconds",
        3.0,
    ));
    let s_ch5 = calc(&with_config_num(
        chill_hist.clone(),
        "multiplierEnemyChilledByYouSeconds",
        5.0,
    ));
    let s_ch9 = calc(&with_config_num(
        chill_hist,
        "multiplierEnemyChilledByYouSeconds",
        9.0,
    ));
    assert!(s_ch3.output().dps > s_ch0.output().dps);
    assert!(s_ch5.output().dps > s_ch3.output().dps);
    assert!(
        (s_ch9.output().dps - s_ch5.output().dps).abs() < 1e-6,
        "2%/s capped at 10% must plateau at 5 seconds ({} vs {})",
        s_ch5.output().dps,
        s_ch9.output().dps
    );

    // 5. Marked targets take 7% increased Damage from Critical Hits (crit leg only, Marked only).
    // Spells cannot miss (hit=1.0), so 1500% increased Critical Hit Chance reaches 100% crit.
    let mark_crit_100 = with_test_ring(
        base_cold_spell_build(),
        &[
            "Your Marked targets take 7% increased Damage from Critical Hits",
            "1500% increased Critical Hit Chance",
        ],
    );
    let s_unmarked = calc(&mark_crit_100);
    let mut marked_build = mark_crit_100;
    marked_build
        .config
        .conditions
        .insert("EnemyMarked".to_string(), true);
    let s_marked = calc(&marked_build);
    assert!((s_marked.output().crit_chance - 1.0).abs() < 1e-6);
    let ratio = s_marked.output().dps / s_unmarked.output().dps;
    assert!(
        (ratio - 1.07).abs() < 1e-3,
        "100%-crit hits against Marked enemy should deal 1.07x damage, got {ratio:.6}"
    );
    let mark_crit_low = with_test_ring(
        base_cold_spell_build(),
        &["Your Marked targets take 7% increased Damage from Critical Hits"],
    );
    let mut mark_crit_low_marked = mark_crit_low.clone();
    mark_crit_low_marked
        .config
        .conditions
        .insert("EnemyMarked".to_string(), true);
    let ratio_low = calc(&mark_crit_low_marked).output().dps / calc(&mark_crit_low).output().dps;
    assert!(
        ratio_low > 1.0 && ratio_low < 1.03,
        "at low crit only the crit leg should get +7% DamageTaken, got {ratio_low:.6}"
    );

    // 6. Critical Strikes have Culling Strike (applies at 100% crit, not at <100% crit) and
    //    +1% Crit Damage Bonus per 5% increased Culling Strike Threshold.
    let crit_cull = with_test_ring(
        base_cold_spell_build(),
        &[
            "Critical Strikes have Culling Strike",
            "1% increased Critical Damage Bonus per 5% increased Culling Strike Threshold",
            "50% increased Culling Strike Threshold",
        ],
    );
    let s_low_crit = calc(&crit_cull);
    assert!(
        (s_low_crit
            .config()
            .multiplier("IncreasedCullingStrikeThreshold")
            - 50.0)
            .abs()
            < 1e-6
    );
    assert!(
        (display_value(s_low_crit.output(), "CullMultiplier") - 1.0).abs() < 1e-6,
        "<100% crit must not apply Critical-Strike-only Culling Strike"
    );
    let crit_cull_100 = with_test_ring(
        base_cold_spell_build(),
        &[
            "Critical Strikes have Culling Strike",
            "1500% increased Critical Hit Chance",
        ],
    );
    let no_cull_100 = with_test_ring(
        base_cold_spell_build(),
        &["1500% increased Critical Hit Chance"],
    );
    let s_cull_100 = calc(&crit_cull_100);
    let s_no_cull_100 = calc(&no_cull_100);
    assert!(
        display_value(s_cull_100.output(), "CullMultiplier") > 1.0
            && s_cull_100.output().combined_dps > s_no_cull_100.output().combined_dps,
        "100% crit with 'Critical Strikes have Culling Strike' must apply cull DPS multiplier"
    );

    // 7. FrozenEnemyRecently implies FrozenEnemyPast8Seconds, and conditionAttacking grants StunImmune.
    let cond_build = with_test_ring(
        base_attack_build(),
        &[
            "+100 to maximum Mana",
            "Recover 1% of maximum Mana per second if you've Frozen a target in the past 8 seconds",
            "Cannot be Light Stunned while Attacking",
        ],
    );
    let s_base = calc(&cond_build);
    let s_frozen_rec = calc(&with_config_bool(
        cond_build.clone(),
        "conditionFrozenEnemyRecently",
        true,
    ));
    assert!(s_frozen_rec.config().condition("FrozenEnemyPast8Seconds"));
    assert!(
        s_frozen_rec.output().mana_regen > s_base.output().mana_regen,
        "FrozenEnemyRecently must imply FrozenEnemyPast8Seconds for mana recovery (base={}, rec={})",
        s_base.output().mana_regen,
        s_frozen_rec.output().mana_regen,
    );
    let s_attacking = calc(&with_config_bool(cond_build, "conditionAttacking", true));
    assert_eq!(
        display_value(s_attacking.output(), "SelfStunChance"),
        0.0,
        "conditionAttacking with 'Cannot be Light Stunned while Attacking' must zero SelfStunChance"
    );

    // 8. Greater Molten Affinity #5 (`hits_ignore_enemy_fire_resistance`) must unlock
    //    `IgnoreFireResistance` with 5 fire items regardless of whether the patch provides
    //    CSD text (1.0.0.5.2+) or relies on the `bonus.text == None` fallback (1.0.0.4.3).
    let molten_entry = data()
        .affinities
        .get("Greater Molten Affinity")
        .expect("Greater Molten Affinity present");
    let fire_ring = || {
        parse_item(
            "Rarity: RARE\n\
             Fire Band\n\
             Ruby Ring\n\
             Implicits: 1\n\
             +25% to Fire Resistance",
        )
    };
    let fire_armour = |name: &str, base: &str| {
        parse_item(&format!(
            "Rarity: RARE\n{name}\n{base}\nImplicits: 0\n+25% to Fire Resistance"
        ))
    };
    let mut molten = base_attack_build()
        .set_item(EquipmentSlot::Ring1, fire_ring())
        .set_item(EquipmentSlot::Ring2, fire_ring())
        .set_item(
            EquipmentSlot::Helmet,
            fire_armour("Fire Helm", "Iron Crown"),
        )
        .set_item(
            EquipmentSlot::BodyArmour,
            fire_armour("Fire Vest", "Full Plate"),
        )
        .set_item(
            EquipmentSlot::Gloves,
            fire_armour("Fire Gloves", "Suede Bracers"),
        );
    molten.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Greater Molten Affinity"]),
    ));
    let s_molten = calc(&molten);
    assert!(
        s_molten.has_flag("IgnoreFireResistance"),
        "5 fire items with Greater Molten Affinity must unlock bonus #5 (IgnoreFireResistance)"
    );

    // Explicitly prove both steps of the `bonus.text == None` fallback chain
    // (`skill_stats` first, then `options.stat_map_catalog`) independently of whether
    // upstream CSD supplies text for `hits_ignore_enemy_fire_resistance`.
    let mut custom_data = data().clone();
    let mut skill_stats_entry = molten_entry.clone();
    skill_stats_entry.id = "Test SkillStats Fallback Affinity".to_string();
    skill_stats_entry.bonuses = vec![pobr_data::catalog::jewel_tables::AffinityBonusDef {
        stat_id: "hits_ignore_enemy_fire_resistance".to_string(),
        value: 1,
        text: None,
    }];
    custom_data
        .affinities
        .insert(skill_stats_entry.id.clone(), skill_stats_entry);
    let mut skill_stats_fallback_build =
        base_attack_build().set_item(EquipmentSlot::Ring1, fire_ring());
    skill_stats_fallback_build.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Test SkillStats Fallback Affinity"]),
    ));
    let s_skill_stats_fallback = calculate_with_data_session(
        &skill_stats_fallback_build,
        &custom_data,
        &DataOrchestratorOptions {
            mode_effective: true,
            ..Default::default()
        },
    )
    .expect("calculate with skill_stats fallback");
    assert!(
        s_skill_stats_fallback.has_flag("IgnoreFireResistance"),
        "bonus.text == None stat in skill_stats must unlock IgnoreFireResistance via fallback"
    );
    let ignore_mod = s_skill_stats_fallback
        .mods_named("IgnoreFireResistance")
        .into_iter()
        .find(|m| {
            m.source
                .as_deref()
                .is_some_and(|s| s.contains("hits_ignore_enemy_fire_resistance = 1"))
        });
    assert!(
        ignore_mod.is_some(),
        "IgnoreFireResistance provenance should prove the bonus.text == None skill_stats fallback ran"
    );

    let mut custom_entry = molten_entry.clone();
    custom_entry.id = "Test Fallback Affinity".to_string();
    custom_entry.bonuses = vec![pobr_data::catalog::jewel_tables::AffinityBonusDef {
        stat_id: "synthetic_affinity_fallback_stat".to_string(),
        value: 17,
        text: None,
    }];
    custom_data
        .affinities
        .insert(custom_entry.id.clone(), custom_entry);
    let custom_catalog = std::sync::Arc::new(pobr_rules::rules::stat_map_engine::StatMapCatalog::new(
        serde_json::from_str(
            r#"{
                "global": {
                    "synthetic_affinity_fallback_stat": {
                        "mods": [{"kind": "flag", "name": "IgnoreColdResistance", "mod_type": "FLAG", "value": true}]
                    }
                }
            }"#,
        )
        .unwrap(),
    ));
    let mut fallback_build = base_attack_build().set_item(EquipmentSlot::Ring1, fire_ring());
    fallback_build.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Test Fallback Affinity"]),
    ));
    let s_opt_cat = calculate_with_data_session(
        &fallback_build,
        &custom_data,
        &DataOrchestratorOptions {
            mode_effective: true,
            stat_map_catalog: Some(custom_catalog),
            ..Default::default()
        },
    )
    .expect("calculate with options.stat_map_catalog");
    assert!(
        s_opt_cat.has_flag("IgnoreColdResistance"),
        "bonus.text == None stat absent from skill_stats must fall back to options.stat_map_catalog"
    );
}

#[test]
fn full_life_and_full_mana_bridging_override_explicit_false_and_surrounded_cull() {
    // 1. Explicit conditionFullLife="false" / conditionFullMana="false" must STILL
    //    bridge to true when "You count as on Full Life/Mana while on Low Life/Mana" applies.
    let mut build = with_test_ring(
        base_attack_build(),
        &[
            "You count as on Full Life while you are on Low Life",
            "You count as on Full Mana while you are on Low Mana",
            "20% increased Damage while on Full Life",
            "20% increased Damage while on Full Mana",
        ],
    );
    build = with_config_bool(build, "conditionLowLife", true);
    build = with_config_bool(build, "conditionFullLife", false);
    build = with_config_bool(build, "conditionLowMana", true);
    build = with_config_bool(build, "conditionFullMana", false);
    let session = calc(&build);
    assert!(
        session.config().condition("FullLife"),
        "Condition:FullLife must override explicit conditionFullLife=false when on Low Life"
    );
    assert!(
        session.config().condition("FullMana"),
        "Condition:FullMana must override explicit conditionFullMana=false when on Low Mana"
    );

    // 2. Surrounded-gated Culling Strike Threshold must be bridged AFTER Surrounded.
    let surrounded_cull = with_test_ring(
        base_attack_build(),
        &[
            "Require 4 fewer enemies to be Surrounded",
            "30% increased Culling Strike Threshold while Surrounded",
        ],
    );
    let s_surrounded = calc(&surrounded_cull);
    assert!(s_surrounded.config().condition("Surrounded"));
    assert!(
        (s_surrounded
            .config()
            .multiplier("IncreasedCullingStrikeThreshold")
            - 30.0)
            .abs()
            < 1e-6,
        "bridge_surrounded must run before summing CullPercent INC"
    );

    // 3. Unknown armour base without rolled defences must NOT falsely satisfy
    //    AllEquippedArmourGrantEnergyShield / AllEquippedArmourGrantEvasion.
    let unknown_helm = parse_item(
        "Rarity: RARE\n\
         Mystery Mask\n\
         Unrecognised Future Helm Base\n\
         Implicits: 0\n\
         +10 to maximum Life",
    );
    let es_chest = parse_item(
        "Rarity: RARE\n\
         Silk Robe\n\
         Tattered Robe\n\
         Energy Shield: 60\n\
         Implicits: 0",
    );
    let unknown_armour_build = base_attack_build()
        .set_item(EquipmentSlot::Helmet, unknown_helm)
        .set_item(EquipmentSlot::BodyArmour, es_chest);
    let s_unknown = calc(&unknown_armour_build);
    assert!(
        !s_unknown
            .config()
            .condition("AllEquippedArmourGrantEnergyShield"),
        "unknown helmet base without rolled ES must conservatively disable AllEquippedArmourGrantEnergyShield"
    );
    assert!(
        !s_unknown
            .config()
            .condition("AllEquippedArmourGrantEvasion"),
        "unknown helmet base without rolled Evasion must conservatively disable AllEquippedArmourGrantEvasion"
    );
}

#[test]
fn newly_modelled_affinity_mechanics_work_end_to_end() {
    // 1-4. Single-event recovery views (Deflect Evasion, Companion Revive, Combo, Low Life).
    let evasion_chest = parse_item(
        "Rarity: RARE\n\
         Wind Coat\n\
         Leather Vest\n\
         Evasion: 500\n\
         Implicits: 0",
    );
    let mut recovery_build = with_test_ring(
        base_attack_build().set_item(EquipmentSlot::BodyArmour, evasion_chest),
        &[
            "Recover 2% of the total Evasion Rating on your Equipped Items as Life over 4 seconds when you Deflect a Hit",
            "Recover 15% of your maximum Life over 4 seconds when a Companion Revives",
            "Recover 1% of maximum Life over 4 seconds per Combo expended for skill use",
            "Recover 100% of your maximum Life on reaching Low Life, no more than once every 30 seconds",
        ],
    );
    let s_no_combo = calc(&recovery_build);
    let life = s_no_combo.output().life;
    assert!(
        life > 100.0,
        "Warrior build must have positive Life, got {life}"
    );
    let equipped_evasion = s_no_combo.config().multiplier("EvasionOnAllArmourItems");
    assert!(equipped_evasion > 0.0);
    assert!(
        (display_value(s_no_combo.output(), "DeflectEvasionLifeRecovery")
            - equipped_evasion * 0.02)
            .abs()
            < 1e-6
    );
    assert_eq!(
        display_value(s_no_combo.output(), "CompanionRevivalLifeRecovery"),
        (life * 0.15).floor()
    );
    assert_eq!(
        display_value(s_no_combo.output(), "LowLifeTriggerLifeRecovery"),
        life.floor()
    );
    assert_eq!(
        display_value(s_no_combo.output(), "ComboExpendedLifeRecovery"),
        0.0
    );

    recovery_build
        .config
        .raw_inputs
        .values
        .insert("multiplierCombo".to_string(), ConfigInputValue::Number(5.0));
    let s_combo = calc(&recovery_build);
    assert_eq!(
        display_value(s_combo.output(), "ComboExpendedLifeRecovery"),
        (s_combo.output().life * 0.05).floor()
    );

    let blocked = with_test_ring(
        recovery_build,
        &[
            "Recover 2% of the total Evasion Rating on your Equipped Items as Life over 4 seconds when you Deflect a Hit",
            "Recover 15% of your maximum Life over 4 seconds when a Companion Revives",
            "Recover 1% of maximum Life over 4 seconds per Combo expended for skill use",
            "Recover 100% of your maximum Life on reaching Low Life, no more than once every 30 seconds",
            "Cannot gain Life",
        ],
    );
    let s_blocked = calc(&blocked);
    for stat in [
        "DeflectEvasionLifeRecovery",
        "CompanionRevivalLifeRecovery",
        "ComboExpendedLifeRecovery",
        "LowLifeTriggerLifeRecovery",
    ] {
        assert_eq!(display_value(s_blocked.output(), stat), 0.0, "{stat}");
    }

    // 5. Periodic free self-cast spell upfront cost bypass.
    let spell_build = with_test_ring(
        base_cold_spell_build(),
        &["Every 7 seconds the next Spell you cast yourself ignores upfront Costs"],
    );
    let s_spell_normal = calc(&spell_build);
    assert!(
        s_spell_normal.output().mana_cost > 0.0,
        "free spell window must remain off unless configured"
    );
    let s_spell_free = calc(&with_config_bool(
        spell_build,
        "conditionNextSpellIgnoresUpfrontCosts",
        true,
    ));
    assert_eq!(
        s_spell_free.output().mana_cost,
        0.0,
        "configured free self-cast spell window must zero upfront mana cost"
    );
    let attack_free = with_config_bool(
        with_test_ring(
            base_attack_build(),
            &["Every 7 seconds the next Spell you cast yourself ignores upfront Costs"],
        ),
        "conditionNextSpellIgnoresUpfrontCosts",
        true,
    );
    assert!(
        calc(&attack_free).output().mana_cost > 0.0,
        "self-cast spell free window must not waive Attack upfront costs"
    );

    // 6. Fire Skills Cover Enemies in Ash for 4 seconds on Hit + conditionEnemyCoveredInAsh.
    let fire_build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            ..CharacterIdentity::default()
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20));
    let fire_ash_build = with_test_ring(
        fire_build,
        &["Fire Skills Cover Enemies in Ash for 4 seconds on Hit"],
    );
    let s_fire_ash = calc(&fire_ash_build);
    assert!(
        display_value(s_fire_ash.output(), "CoveredInAshUptime") > 0.0,
        "hitting Fire skill must report CoveredInAshUptime"
    );
    let cold_ash_build = with_test_ring(
        base_cold_spell_build(),
        &["Fire Skills Cover Enemies in Ash for 4 seconds on Hit"],
    );
    assert_eq!(
        display_value(calc(&cold_ash_build).output(), "CoveredInAshUptime"),
        0.0,
        "non-Fire skill must not report CoveredInAshUptime"
    );
    let s_ash_enabled = calc(&with_config_bool(
        fire_ash_build,
        "conditionEnemyCoveredInAsh",
        true,
    ));
    let ignite_without_ash = display_value(s_fire_ash.output(), "IgniteChancePerHit");
    let ignite_with_ash = display_value(s_ash_enabled.output(), "IgniteChancePerHit");
    assert!(
        ignite_with_ash > ignite_without_ash,
        "conditionEnemyCoveredInAsh must apply +100% enemy Flammability magnitude ({ignite_without_ash} -> {ignite_with_ash})",
    );

    // 7. Enemies you Shock are Blinded for 4 seconds.
    let shock_blind_build = with_test_ring(
        base_attack_build(),
        &[
            "+1000 to Evasion Rating",
            "Enemies you Shock are Blinded for 4 seconds",
        ],
    );
    let s_unshocked = calc(&shock_blind_build);
    let s_shocked = calc(&with_config_bool(
        shock_blind_build,
        "conditionEnemyShocked",
        true,
    ));
    assert!(
        !s_unshocked.config().condition("EnemyBlinded"),
        "Blind on Shock must not activate without Shocked enemy"
    );
    assert!(
        s_shocked.config().condition("EnemyBlinded"),
        "Blind on Shock must mark Shocked enemy as Blinded in effective mode"
    );
    assert!(
        s_shocked.output().evade_chance > s_unshocked.output().evade_chance,
        "Blind on Shock must lower Shocked enemy Accuracy ({} -> {})",
        s_unshocked.output().evade_chance,
        s_shocked.output().evade_chance,
    );

    // 8. Enemies are Maimed for 4 seconds after becoming Unpinned.
    let maim_unpin_build = with_test_ring(
        base_attack_build(),
        &[
            "+500 to Accuracy Rating",
            "Enemies are Maimed for 4 seconds after becoming Unpinned",
        ],
    );
    let s_before_unpin = calc(&maim_unpin_build);
    let s_after_unpin = calc(&with_config_bool(
        maim_unpin_build,
        "conditionEnemyBecameUnpinnedRecently",
        true,
    ));
    assert!(!s_before_unpin.config().condition("EnemyMaimed"));
    assert!(s_after_unpin.config().condition("EnemyMaimed"));
    assert!(
        s_after_unpin.output().hit_chance > s_before_unpin.output().hit_chance,
        "Maim after Unpinned must lower enemy Evasion (-15% inc) and raise hit chance ({} -> {})",
        s_before_unpin.output().hit_chance,
        s_after_unpin.output().hit_chance,
    );
}

#[test]
fn affinity_metadata_queue_unique_desecrated_and_lazy_index() {
    // 1. Duplicate text in Enchant section: `{enchant}{rune}` then `{crafted}` must NOT
    //    reuse the rune metadata for the crafted line.
    let dup_ring = parse_item(
        "Rarity: RARE\n\
         Dual Line Band\n\
         Gold Ring\n\
         Implicits: 0\n\
         {enchant}{rune}+12% to Fire Resistance\n\
         {crafted}+12% to Fire Resistance",
    );
    let mut dup_build = base_attack_build().set_item(EquipmentSlot::Ring1, dup_ring);
    dup_build.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Lesser Molten Affinity"]),
    ));
    let s_dup = calc(&dup_build);
    assert!(
        s_dup.mods_named("FireDamage").iter().any(|m| {
            m.source
                .as_deref()
                .is_some_and(|s| s.contains("Lesser Molten Affinity (fire 1 -> #1/3)"))
        }),
        "crafted line following an identical-text rune line must still count for fire affinity"
    );

    // 1b. Unique item carrying a `{desecrated}` Abyss mod checks Abyss pool BEFORE
    //     GEN_UNIQUE (`AbyssModBeltKurgalPrefixGainArmourPercentOfMana` has `armour` + `mana`,
    //     whereas the GEN_UNIQUE counterpart has only `mana`).
    let unique_desecrated_belt = parse_item(
        "Rarity: UNIQUE\n\
         Test Unique Belt\n\
         Rawhide Belt\n\
         Implicits: 0\n\
         {desecrated}Gain 10% of Maximum Mana as Armour",
    );
    let mut ud_build = base_attack_build().set_item(EquipmentSlot::Belt, unique_desecrated_belt);
    ud_build.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Lesser Resilience Affinity"]),
    ));
    let s_ud = calc(&ud_build);
    assert!(
        s_ud.mods_named("Armour").iter().any(|m| {
            m.source
                .as_deref()
                .is_some_and(|s| s.contains("Lesser Resilience Affinity (armour 1 -> #1/3)"))
        }),
        "Unique item with {{desecrated}} Abyss mod must match DOMAIN_ABYSS before GEN_UNIQUE"
    );

    // 2. Lazy AffinityModIndex & `jewel_tables.json` release under memory-releasing backend
    //    (mirrors WASM cold start): loading BuildData and calculating a build without an
    //    affinity jewel must NOT read `overlay/stat_descriptions.json`.
    let version_dir = pobr_gamedata::current_data_dir();
    let mut files = std::collections::BTreeMap::new();
    fn walk(
        root: &std::path::Path,
        dir: &std::path::Path,
        prefix: &str,
        out: &mut std::collections::BTreeMap<String, Vec<u8>>,
    ) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, prefix, out);
            } else if path.extension().is_some_and(|ext| ext == "json") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(format!("{prefix}{rel}"), std::fs::read(&path).unwrap());
            }
        }
    }
    walk(&version_dir, &version_dir, "", &mut files);
    if let Some(common) = version_dir.parent().map(|p| p.join("overlay-common"))
        && common.is_dir()
    {
        walk(&common, &common, "overlay-common/", &mut files);
    }

    let mut corrupt_sd_files = files.clone();
    corrupt_sd_files.insert(
        "overlay/stat_descriptions.json".to_string(),
        b"{invalid".to_vec(),
    );
    let cold_without_sd = pobr_gamedata::GameData::from_memory_releasing(corrupt_sd_files, true);
    let cold_data_without_sd = pobr_build::BuildData::load(&cold_without_sd)
        .expect("cold BuildData::load must not read or parse overlay/stat_descriptions.json");
    assert!(!cold_data_without_sd.affinity_mod_index.is_initialized());
    calculate_with_data_session(
        &base_attack_build(),
        &cold_data_without_sd,
        &DataOrchestratorOptions::default(),
    )
    .expect("plain build calculation must not read overlay/stat_descriptions.json");

    let game_data = pobr_gamedata::GameData::from_memory_releasing(files, true);
    let cold_data = pobr_build::BuildData::load(&game_data).expect("cold load BuildData");
    assert!(
        !cold_data.affinity_mod_index.is_initialized(),
        "BuildData::load must not eagerly parse 14 MB stat_descriptions.json on cold start"
    );
    let released_read =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| game_data.jewel_tables()));
    match released_read {
        Err(_) => assert!(cfg!(debug_assertions), "only a debug build panics"),
        Ok(result) => {
            let error = result
                .expect_err(
                    "base/jewel_tables.json must be released immediately after BuildData::load",
                )
                .to_string();
            assert!(error.contains("released"), "{error}");
        }
    }

    // Calculating a build without any affinity jewel must keep AffinityModIndex uninitialized.
    let plain = base_attack_build();
    calculate_with_data_session(&plain, &cold_data, &DataOrchestratorOptions::default())
        .expect("calculate plain build");
    assert!(
        !cold_data.affinity_mod_index.is_initialized(),
        "builds without affinity jewels must not initialize AffinityModIndex"
    );

    // Calculating a build WITH an affinity jewel lazily initializes the filtered index once.
    let s_lazy =
        calculate_with_data_session(&dup_build, &cold_data, &DataOrchestratorOptions::default())
            .expect("calculate affinity build");
    assert!(
        cold_data.affinity_mod_index.is_initialized(),
        "affinity build must lazily initialize AffinityModIndex"
    );
    let skeletons = cold_data.affinity_mod_index.get().template_skeleton_count();
    assert!(
        (1_000..6_000).contains(&skeletons),
        "descriptor filtering should keep only equipment-mod skeletons, got {skeletons}"
    );
    assert!(
        s_lazy.mods_named("FireDamage").iter().any(|m| {
            m.source
                .as_deref()
                .is_some_and(|s| s.contains("Lesser Molten Affinity (fire 1 -> #1/3)"))
        }),
        "lazy index must resolve affinity bonuses identically"
    );
}

#[test]
fn affinities_disabled_skips_gem_quality_level_and_never_loads_index() {
    use pobr_build::calc_orchestrator::passive_jewel_state;
    use pobr_build::calculate_skill_metrics;
    use pobr_data::catalog::jewel_tables::AffinityBonusDef;

    // Load a cold BuildData with corrupt stat_descriptions.json so any
    // accidental attempt to deserialize the 14 MB index fails immediately.
    let version_dir = pobr_gamedata::current_data_dir();
    let mut files = std::collections::BTreeMap::new();
    fn walk(
        root: &std::path::Path,
        dir: &std::path::Path,
        prefix: &str,
        out: &mut std::collections::BTreeMap<String, Vec<u8>>,
    ) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, prefix, out);
            } else if path.extension().is_some_and(|ext| ext == "json") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(format!("{prefix}{rel}"), std::fs::read(&path).unwrap());
            }
        }
    }
    walk(&version_dir, &version_dir, "", &mut files);
    if let Some(common) = version_dir.parent().map(|p| p.join("overlay-common"))
        && common.is_dir()
    {
        walk(&common, &common, "overlay-common/", &mut files);
    }
    let game_data = pobr_gamedata::GameData::from_memory_releasing(files, true);
    let mut cold_data = pobr_build::BuildData::load(&game_data).expect("cold load BuildData");

    // Register a synthetic affinity that grants BOTH gem quality and gem level at 1 cold item.
    let base_entry = cold_data
        .affinities
        .get("Lesser Glacial Affinity")
        .expect("Lesser Glacial Affinity")
        .clone();
    let mut quality_entry = base_entry;
    quality_entry.id = "Test Gem Quality Affinity".to_string();
    quality_entry.bonuses = vec![
        AffinityBonusDef {
            stat_id: "test_cold_gem_quality".to_string(),
            value: 10,
            text: Some("+10% to Quality of all Cold Skills".to_string()),
        },
        AffinityBonusDef {
            stat_id: "test_cold_gem_level".to_string(),
            value: 2,
            text: Some("+2 to Level of all Cold Skills".to_string()),
        },
    ];
    cold_data
        .affinities
        .insert(quality_entry.id.clone(), quality_entry);

    let cold_ring = || {
        parse_item("Rarity: RARE\nCold Band\nSapphire Ring\nImplicits: 1\n+20% to Cold Resistance")
    };
    let mut build = base_cold_spell_build()
        .set_item(EquipmentSlot::Ring1, cold_ring())
        .set_item(EquipmentSlot::Ring2, cold_ring());
    build.socket_groups[0].include_in_full_dps = true;
    build.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Test Gem Quality Affinity"]),
    ));

    let disabled = DataOrchestratorOptions {
        affinities: false,
        full_dps: true,
        ..DataOrchestratorOptions::default()
    };

    // 1. passive_jewel_state must skip quality folding and keep AffinityModIndex cold.
    let _ = passive_jewel_state(&build, &cold_data);
    assert!(
        !cold_data.affinity_mod_index.is_initialized(),
        "passive_jewel_state must not load AffinityModIndex"
    );

    // 2. calculate_with_data_session, diagnose, calculate_skill_metrics, and full_dps
    // with affinities=false must all keep AffinityModIndex uninitialized and must not
    // leak gem quality or gem level bonuses.
    let diag_off = diagnose(&build, &cold_data, &disabled).expect("diagnose affinities=false");
    assert_eq!(diag_off.main_skill.as_ref().unwrap().quality, 0);
    assert_eq!(diag_off.main_skill.as_ref().unwrap().bonus_levels, 0);
    let _ = calculate_skill_metrics(&build, &cold_data, &disabled)
        .expect("calculate_skill_metrics affinities=false");
    let _ = pobr_build::calc_orchestrator::full_dps::calculate(&build, &cold_data, &disabled)
        .expect("full_dps affinities=false");
    assert!(
        !cold_data.affinity_mod_index.is_initialized(),
        "affinities=false must never deserialize/initialize the 14 MB AffinityModIndex"
    );

    // 3. Enabling affinities applies BOTH gem quality (+10) and gem level (+2) and loads the index.
    let diag_on = diagnose(
        &build,
        &cold_data,
        &DataOrchestratorOptions {
            affinities: true,
            ..DataOrchestratorOptions::default()
        },
    )
    .expect("diagnose affinities=true");
    assert!(cold_data.affinity_mod_index.is_initialized());
    assert_eq!(diag_on.main_skill.as_ref().unwrap().quality, 10);
    assert_eq!(diag_on.main_skill.as_ref().unwrap().bonus_levels, 2);
}

#[test]
fn duplicate_affinity_jewel_respects_limited_to_one_and_weapon_swap_granted_socket_and_ambiguity() {
    let d = data();
    let opts = DataOrchestratorOptions {
        mode_effective: true,
        ..DataOrchestratorOptions::default()
    };

    // 1. Duplicate Pale Sovereign's Demand: Limited to: 1 keeps only the first jewel
    // (no doubled modifiers, no doubled gem levels, and reports a Limited to: 1 diagnostic).
    let fire_spell_build = || {
        Build::new()
            .with_character(CharacterIdentity {
                level: 90,
                class_name: "Witch".to_string(),
                ..CharacterIdentity::default()
            })
            .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
    };
    let fire_ring =
        || parse_item("Rarity: RARE\nFire Band\nRuby Ring\nImplicits: 1\n+25% to Fire Resistance");
    let mut single = fire_spell_build().set_item(EquipmentSlot::Ring1, fire_ring());
    single.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Lesser Molten Affinity"]),
    ));
    let mut doubled = single.clone();
    doubled.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Lesser Molten Affinity"]),
    ));
    let s_single = calc(&single);
    let diag_dup = diagnose(&doubled, d, &opts).expect("diagnose duplicate affinity");
    assert_eq!(
        s_single.mods_named("FireDamage").len(),
        1,
        "single Pale Sovereign's Demand should grant one FireDamage modifier"
    );
    assert_eq!(
        diag_dup.session.mods_named("FireDamage").len(),
        1,
        "duplicate Pale Sovereign's Demand must not double affinity bonuses"
    );
    assert_eq!(
        diag_dup.session.output().dps,
        s_single.output().dps,
        "duplicate Pale Sovereign's Demand must not change DPS"
    );
    assert!(
        diag_dup
            .unparsed_lines
            .iter()
            .any(|msg| msg.contains("Limited to: 1") && msg.contains("jewel.2")),
        "expected Limited to: 1 notice for duplicate affinity jewel, got {:?}",
        diag_dup.unparsed_lines
    );
    let dup_usage = line_usage(&diag_dup, &doubled, d);
    let dup_line = dup_usage
        .lines
        .iter()
        .find(|row| row.source_id.as_deref() == Some("jewel.2"))
        .expect("ledger row for duplicate affinity jewel");
    assert_eq!(dup_line.status, LineStatus::Inactive, "{dup_line:?}");
    assert!(
        dup_line
            .reason
            .as_deref()
            .is_some_and(|r| r.contains("Limited to: 1")),
        "{dup_line:?}"
    );

    // 2. Weapon-set swap recomputes Affinity bonuses based on the active weapon set.
    let fire_focus =
        parse_item("Rarity: RARE\nFlame Focus\nTwig Focus\nImplicits: 0\n+25% to Fire Resistance");
    let plain_focus = parse_item("Rarity: NORMAL\nTwig Focus\nImplicits: 0");
    let mut swap_build = Build::new()
        .with_character(CharacterIdentity {
            level: 90,
            class_name: "Witch".to_string(),
            ..CharacterIdentity::default()
        })
        .add_socket_group(SocketGroup::new().with_gem_skill("FireballPlayer", 20))
        .set_item(EquipmentSlot::Weapon2, fire_focus);
    swap_build.set_inactive_weapon(WeaponSet::Second, EquipmentSlot::Weapon2, plain_focus);
    swap_build.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Lesser Molten Affinity"]),
    ));
    let on_set1 = calc(&swap_build);
    let on_set2 = calc(&swap_build.with_weapon_set(WeaponSet::Second));
    assert!(
        on_set1.mods_named("FireDamage").iter().any(|m| {
            m.source
                .as_deref()
                .is_some_and(|s| s.contains("Lesser Molten Affinity (fire 1 -> #1/3)"))
        }),
        "Weapon Set 1 fire focus should unlock Lesser Molten Affinity"
    );
    assert!(
        on_set2.mods_named("FireDamage").is_empty(),
        "Switching to Weapon Set 2 (plain focus) must drop the affinity bonus"
    );
    assert!(
        on_set1.output().dps > on_set2.output().dps,
        "Weapon Set 1 fire affinity bonus must raise Fireball DPS"
    );

    // 3. Granted-socket Affinity jewel (Sinister socket 62152 unlocked by a jewel's
    // "Allocates 1 Sinister Jewel Socket") resolves its bonus and reports `holder` in line_usage.
    let unlocker = parse_item(
        "Rarity: UNIQUE\nVoices Unlocker\nRuby\nImplicits: 0\nAllocates 1 Sinister Jewel Socket",
    );
    let mut granted_build = fire_spell_build().set_item(EquipmentSlot::Ring1, fire_ring());
    granted_build.jewels.push((JewelSocket::Node(1), unlocker));
    granted_build.granted_socket_jewels.push((
        62152,
        pale_sovereign(&["Grants Lesser Molten Affinity"]),
        None,
    ));
    let diag_granted =
        diagnose(&granted_build, d, &opts).expect("diagnose granted socket affinity");
    assert!(
        diag_granted
            .session
            .mods_named("FireDamage")
            .iter()
            .any(|m| {
                m.source
                    .as_deref()
                    .is_some_and(|s| s.contains("Lesser Molten Affinity (fire 1 -> #1/3)"))
            }),
        "Affinity jewel in unlocked granted socket must apply"
    );
    let granted_usage = line_usage(&diag_granted, &granted_build, d);
    let granted_row = granted_usage
        .lines
        .iter()
        .find(|row| {
            row.source_id.as_deref() == Some("jewel.2")
                && row.text.as_deref() == Some("Grants Lesser Molten Affinity")
        })
        .expect("ledger row for granted-socket affinity jewel");
    assert_eq!(
        granted_row.holder.as_deref(),
        Some("Diamond"),
        "granted-socket jewel must resolve its holder base name: {granted_row:?}"
    );

    // 4. Ambiguous tag match emits the ambiguity diagnostic.
    let ambiguous_ring = parse_item(
        "Rarity: UNIQUE\n\
         Ambiguous Test\n\
         Gold Ring\n\
         Implicits: 0\n\
         Gain 10% of Physical Damage as Extra Fire Damage per Ruby Socketed",
    );
    let mut amb_build = base_attack_build().set_item(EquipmentSlot::Ring1, ambiguous_ring);
    amb_build.jewels.push((
        JewelSocket::Tree,
        pale_sovereign(&["Grants Lesser Molten Affinity"]),
    ));
    let diag_amb = diagnose(&amb_build, d, &opts).expect("diagnose ambiguous affinity");
    assert!(
        diag_amb
            .unparsed_lines
            .iter()
            .any(|msg| msg.contains("Lesser Molten Affinity")
                && msg.contains("ambiguous fire modifier tag")
                && msg.contains("ring1")),
        "expected ambiguity diagnostic for ring1, got {:?}",
        diag_amb.unparsed_lines
    );
}
