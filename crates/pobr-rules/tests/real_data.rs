//! Parser and stat-map regressions against the active release.
use pobr_calc::model::modifier::{ActorRef, ModExpansion, ModTag, ModValue};
use pobr_data::catalog::parser_rules::ModParserRulesDoc;
use pobr_data::modifier::ModType;
use pobr_rules::parse::mod_parser::{CompiledParserRules, ParseStatus, compiled, parse_mod_engine};
use pobr_rules::rules::stat_map_engine::{MappedOutcome, StatMapCatalog, map_stat};

#[path = "../src/parse/mod_parser/test_data.rs"]
mod test_data;
#[path = "../src/parse/mod_parser/test_rules.rs"]
mod test_rules;
use test_data::test_data_dir;

fn real_rules() -> CompiledParserRules {
    let doc = serde_json::from_slice(
        &std::fs::read(test_data_dir().join("overlay/mod_parser_rules.json")).unwrap(),
    )
    .unwrap();
    CompiledParserRules::compile_for_tables(
        &doc,
        &[],
        &Default::default(),
        test_data::test_skill_type_table(),
    )
    .unwrap()
}

/// The repository's real rule data compiles successfully across all
/// tables (full coverage of the pattern subset syntax — nothing falls
/// outside it).
#[test]
fn compiles_real_data() {
    // Load the real rule table for the **active** data version and
    // compile it fully — this is a version-independent sanity check:
    // counts grow with each version (91/775/682 for 4.5.0.3.4, 95/788/686
    // for 4.5.2.1.3), so we assert lower bounds ("sufficiently
    // populated") rather than exact values, keeping the test valid
    // across any data version (same approach as the multi_version smoke
    // test).
    let path = test_data_dir().join("overlay/mod_parser_rules.json");
    let json = std::fs::read_to_string(path).unwrap();
    let doc: ModParserRulesDoc = serde_json::from_str(&json).unwrap();
    let c = CompiledParserRules::compile_for_tables(
        &doc,
        &[],
        &Default::default(),
        test_data::test_skill_type_table(),
    )
    .expect("the real rule table should compile completely");
    assert!(c.forms.len() >= 85, "forms={}", c.forms.len());
    assert!(c.name_map.len() >= 750, "name_map={}", c.name_map.len());
    assert!(
        c.tag_phrases.len() >= 650,
        "tag_phrases={}",
        c.tag_phrases.len()
    );
}

#[test]
fn special_resistance_expansions_retain_scope_through_actor_wrappers() {
    let rules = test_rules::test_compiled_rules();
    for line in [
        "Elemental Resistances are Zero",
        "You have no Elemental Resistances",
        "Enemies in your Presence have no Elemental Resistances",
    ] {
        let outcome = parse_mod_engine(line, &rules);
        assert!(outcome.is_complete(), "{line}: {outcome:?}");
        assert_eq!(parse_mod_engine(line, &rules), outcome, "cached {line}");
        let modifiers: Vec<_> = outcome
            .mods
            .iter()
            .flat_map(|modifier| {
                modifier
                    .value
                    .as_nested_mods()
                    .unwrap_or(std::slice::from_ref(modifier))
            })
            .collect();
        assert_eq!(modifiers.len(), 3, "{line}");
        for modifier in modifiers {
            assert_eq!(modifier.mod_type, ModType::Override, "{line}");
            assert_eq!(
                modifier.expanded_from,
                Some(ModExpansion::AllElementalResistance),
                "{line}: {modifier:?}",
            );
        }
    }
}

#[test]
fn life_convert_to_es_strips_maximum_prefix() {
    // Vendor's "N% of Maximum Life Converted to Energy Shield" leading name gets aliased
    // by extraction-time normalization to `MaximumLife`, but the pool-conversion families
    // `ConvertTo<Dst>`/`GainAs<Dst>` need vendor's short pool name `Life`
    // (calc/defence.rs rebuilds the lookup name as `{src}ConvertTo{dst}` with src=`Life`;
    // vendor CalcDefence.lua:92). The engine must produce `LifeConvertToEnergyShield`, not
    // `MaximumLifeConvertToEnergyShield` (the latter misses the conversion matrix lookup →
    // the conversion is silently dropped).
    let r = real_rules();
    let o = parse_mod_engine("5% of Maximum Life Converted to Energy Shield", &r);
    assert_eq!(o.status, ParseStatus::Parsed, "unparsed={:?}", o.unparsed);
    assert!(
        o.mods
            .iter()
            .any(|m| m.name.as_str() == "LifeConvertToEnergyShield"),
        "should produce LifeConvertToEnergyShield: {:?}",
        o.mods
    );
    assert!(
        !o.mods
            .iter()
            .any(|m| m.name.as_str() == "MaximumLifeConvertToEnergyShield"),
        "should not leave MaximumLifeConvertToEnergyShield behind: {:?}",
        o.mods
    );
}

#[test]
fn attack_and_cast_speed_splits_to_attack_cast() {
    // Vendor's "attack and cast speed" maps to the generic name `Speed` (no attack/cast
    // flag); PoBR's speed bucket aggregates by name over [AttackSpeed,CastSpeed,SkillSpeed]
    // and doesn't consume a bare `Speed`, so it's split into AttackSpeed + CastSpeed
    // (matching legacy's expand_compound, legacy.rs:735).
    let r = real_rules();
    let o = parse_mod_engine("8% increased Attack and Cast Speed", &r);
    assert_eq!(o.status, ParseStatus::Parsed, "unparsed={:?}", o.unparsed);
    assert!(
        o.mods.iter().any(|m| m.name.as_str() == "AttackSpeed"
            && m.mod_type == ModType::Inc
            && m.value == ModValue::Number(8.0)),
        "should produce AttackSpeed Inc 8: {:?}",
        o.mods
    );
    assert!(
        o.mods
            .iter()
            .any(|m| m.name.as_str() == "CastSpeed" && m.value == ModValue::Number(8.0)),
        "should produce CastSpeed Inc 8: {:?}",
        o.mods
    );
    assert!(
        !o.mods.iter().any(|m| m.name.as_str() == "Speed"),
        "should not leave a bare Speed behind: {:?}",
        o.mods
    );
}

#[test]
fn parses_dodge_roll_distance_modifiers() {
    let r = real_rules();
    for (line, expected, expected_tag) in [
        ("+0.3 metres to Dodge Roll distance", 0.3, None),
        ("+1 metre to Dodge Roll distance", 1.0, None),
        (
            "+0.5 metres to Dodge Roll distance while [Surrounded]",
            0.5,
            Some(ModTag::condition("Surrounded", false)),
        ),
        (
            "+2 metres to Dodge Roll distance if you haven't Dodge Rolled Recently",
            2.0,
            Some(ModTag::condition("DodgeRolledRecently", true)),
        ),
        (
            "-1 metre to Dodge Roll distance if you've Dodge Rolled Recently",
            -1.0,
            Some(ModTag::condition("DodgeRolledRecently", false)),
        ),
    ] {
        let o = parse_mod_engine(line, &r);
        assert_eq!(o.status, ParseStatus::Parsed, "{line}: {:?}", o.unparsed);
        assert_eq!(o.mods.len(), 1, "{line}: {:?}", o.mods);
        let m = &o.mods[0];
        assert_eq!(m.name.as_str(), "DodgeRollDistance");
        assert_eq!(m.mod_type, ModType::Base);
        assert_eq!(m.value, ModValue::Number(expected), "{line}");
        assert_eq!(
            m.tags,
            expected_tag.into_iter().collect::<Vec<_>>(),
            "{line}"
        );
    }
}

#[test]
fn enemies_you_verb_stem_normalizes_to_past_participle_enemy_condition() {
    let r = real_rules();
    for (line, expected_stat, expected_cond) in [
        (
            "Enemies you Curse have -5% to Chaos Resistance",
            "ChaosResistance",
            "EnemyCursed",
        ),
        (
            "Enemies you Shock have -10% to Lightning Resistance",
            "LightningResistance",
            "EnemyShocked",
        ),
    ] {
        let o = parse_mod_engine(line, &r);
        assert_eq!(o.status, ParseStatus::Parsed, "{line}: {:?}", o.unparsed);
        let outer = o
            .mods
            .iter()
            .find(|m| m.name.as_str() == "EnemyModifier")
            .unwrap_or_else(|| panic!("expected EnemyModifier for {line}: {:?}", o.mods));
        let inner = outer
            .value
            .as_nested_mods()
            .expect("EnemyModifier should carry nested mods");
        let m = inner
            .iter()
            .find(|m| m.name.as_str() == expected_stat)
            .unwrap_or_else(|| panic!("expected {expected_stat} in {inner:?}"));
        assert!(
            m.tags.iter().any(
                |t| matches!(t, ModTag::Condition { var, negated: false, .. } if var == expected_cond)
            ),
            "{line} should tag with {expected_cond}, got {:?}",
            m.tags
        );
    }
}

#[test]
fn real_vendor_parent_condition_reads_the_parent_snapshot() {
    use pobr_calc::{CalcConfig, ModDb};
    use pobr_data::catalog::parser_rules::{ModParserRulesDoc, SpecialModsDef};
    use pobr_rules::parse::mod_parser::{CompiledParserRules, parse_mod_engine};
    let file = test_data_dir().join("generated/special_vendor.json");
    let data: SpecialModsDef = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let definition = data
        .entries
        .into_iter()
        .find(|e| e.id == "vnd_minions_deal_d_increased_damage_while_yo_3bac6e88")
        .unwrap();
    let id = definition.id.clone();
    let compiled =
        CompiledParserRules::compile_with_special(&ModParserRulesDoc::default(), &[definition])
            .unwrap();
    let text = "Minions deal 30% increased Damage while you are affected by a Herald";
    let parsed = parse_mod_engine(text, &compiled);
    assert_eq!(parsed.special_meta.unwrap().entry_id, id);
    assert_eq!(parsed.mods.len(), 1);
    assert_eq!(parsed.mods[0].source.as_deref(), Some(text));
    let mut minion = ModDb::new();
    minion.add_list(
        parsed.mods[0]
            .value
            .as_nested_mods()
            .unwrap()
            .iter()
            .cloned(),
    );
    let local = CalcConfig::new().with_condition("AffectedByHerald", true);
    assert_eq!(minion.sum(ModType::Inc, &local, &["Damage".into()]), 0.0);
    for (parent, expected) in [(0.0, 0.0), (1.0, 30.0)] {
        let cfg =
            CalcConfig::new().with_actor_multiplier(ActorRef::Parent, "AffectedByHerald", parent);
        assert_eq!(minion.sum(ModType::Inc, &cfg, &["Damage".into()]), expected);
    }
}

#[test]
fn oisin_native_stat_keeps_both_leech_eligibility_flags() {
    let path = test_data_dir().join("overlay/skill_stat_map.json");
    let catalog =
        StatMapCatalog::new(serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap())
            .with_skill_type_table(test_data::test_skill_type_table());
    assert!(
        matches!(
            map_stat(
                &catalog,
                "SupportOisinsOathPlayer",
                None,
                "mana_leech_from_elemental_instead",
                1.0,
            ),
            MappedOutcome::Unknown
        ),
        "SupportOisinsOathPlayer retired from skill_stat_map in W9-3a"
    );
    let mods =
        pobr_rules::rules::skill_stats::skill_modifiers("mana_leech_from_elemental_instead", 1.0)
            .expect("native Oisin's Oath leech flags");
    assert_eq!(mods.len(), 2);
    let mut db = pobr_calc::ModDb::new();
    db.add_list(mods);
    for flag in [
        "ManaLeechBasedOnElementalDamage",
        "Condition:NoManaLeechFromPhysicalDamage",
    ] {
        assert!(db.flag(&pobr_calc::CalcConfig::attack(), flag));
    }
}

#[test]
fn mod_flag_or_weapon_phrases_fail_closed_in_real_rules() {
    let rules = real_rules();
    for line in [
        "20% increased Damage with Axes or Swords",
        "20% increased Damage with Claws or Daggers",
        "Axe or Sword Attacks deal 20% increased Damage",
        "Claw or Dagger Attacks deal 20% increased Damage",
    ] {
        let outcome = parse_mod_engine(line, &rules);
        assert_eq!(
            outcome.status,
            ParseStatus::Unsupported,
            "{line}: must fail closed instead of dropping ModFlagOr ({outcome:?})"
        );
        assert!(outcome.mods.is_empty(), "{line}: {outcome:?}");
    }

    // Explicitly non-restrictive Global tags in name_map and flag_phrases still parse cleanly.
    let global_phys = parse_mod_engine("12% increased Global Physical Damage", &rules);
    assert!(global_phys.is_complete(), "{global_phys:?}");
    let global_es = parse_mod_engine("+50 to maximum Life, Mana and Global Energy Shield", &rules);
    assert!(global_es.is_complete(), "{global_es:?}");
    assert_eq!(global_es.mods.len(), 3);
}
