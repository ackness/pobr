use crate::support::parse_mod;
use pobr_calc::{CalcConfig, ModDb, ModTag, ModValue};
use pobr_data::prelude::*;
use pobr_rules::parse::mod_cache::ModCache;
use pobr_rules::parse::mod_parser::{ParseOutcome, ParseStatus};

#[test]
fn wildsurge_requires_the_whole_block_and_scopes_each_modifier() {
    // Native keystone_wildsurge_incantation, passive node 49363.
    let lines = [
        "[Storm|Storm] and [Plant|Plant] [Spell|Spells]:",
        "• deal 50% more damage",
        "• cost 50% less",
        "• have 75% less duration",
    ];
    for line in lines {
        assert!(!parse_mod(line).unwrap().is_complete(), "{line}");
    }
    let parsed = parse_mod(&lines.join(" ")).unwrap();
    assert!(parsed.is_complete(), "{parsed:?}");
    assert_eq!(parsed.mods.len(), 3);
    let mut db = ModDb::new();
    db.add_list(parsed.mods);
    let storm = crate::support::test_skill_type_table()
        .from_name("Storm")
        .unwrap();
    let plant = crate::support::test_skill_type_table()
        .from_name("Plant")
        .unwrap();
    for (types, applies) in [
        (SkillTypes::SPELL | storm.clone(), true),
        (SkillTypes::SPELL | plant.clone(), true),
        (SkillTypes::SPELL | storm.clone() | plant.clone(), true),
        (SkillTypes::SPELL, false),
        (SkillTypes::ATTACK | plant, false),
        (storm, false),
    ] {
        let cfg = CalcConfig::default().with_skill_types(types.clone());
        for (name, factor) in [("Damage", 1.5), ("Cost", 0.5), ("Duration", 0.25)] {
            assert_eq!(
                db.more(&cfg, &[ModName::from(name)]),
                if applies { factor } else { 1.0 },
                "{types:?} {name}"
            );
        }
    }
}

#[test]
fn elemental_resistance_inversion_chance_is_a_fraction() {
    for (text, expected) in [
        (
            "[Hit|Hits] have 15% chance to treat Enemy Monster [ElementalDamage|Elemental] [Resistances|Resistance] values as inverted",
            0.15,
        ),
        (
            "Hits have 100% chance to treat Enemy Monster Elemental Resistance values as inverted",
            1.0,
        ),
        (
            "Hits have 0.5% chance to treat Enemy Monster Elemental Resistance values as inverted",
            0.005,
        ),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert!(parsed.is_complete(), "{text}: {parsed:?}");
        assert_eq!(parsed.mods.len(), 1, "{text}: {parsed:?}");
        let modifier = &parsed.mods[0];
        assert_eq!(modifier.name.as_str(), "HitsInvertEleResChance");
        assert_eq!(modifier.mod_type, ModType::Base);
        assert_eq!(modifier.value.as_number(), Some(expected), "{text}");
    }
}

#[test]
fn splinter_poison_rules_remain_local_until_the_weapon_slot_is_known() {
    use pobr_data::item::EquipmentSlot;
    use pobr_data::skill::SkillTypes;
    use pobr_rules::ingest::item::apply_weapon_hand_conditions;

    for (text, name, kind) in [
        (
            "Always Poison on Hit with this weapon",
            "PoisonChance",
            ModType::Override,
        ),
        (
            "Any number of Poisons from this Weapon can affect a target at the same time",
            "PoisonStacksUnlimited",
            ModType::Flag,
        ),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert!(parsed.is_complete(), "{text}: {parsed:?}");
        assert_eq!(parsed.mods.len(), 1);
        assert_eq!(parsed.mods[0].name.as_str(), name);
        assert_eq!(parsed.mods[0].mod_type, kind);
        assert!(!parsed.mods[0].matches(&CalcConfig::attack()));
        for (slot, matching, other) in [
            (EquipmentSlot::Weapon1, "MainHandAttack", "OffHandAttack"),
            (EquipmentSlot::Weapon2, "OffHandAttack", "MainHandAttack"),
        ] {
            let mut mods = parsed.mods.clone();
            apply_weapon_hand_conditions(&mut mods, slot);
            let attack = CalcConfig::attack().with_condition(matching, true);
            assert!(mods[0].matches(&attack), "{text}: {slot:?}");
            assert!(!mods[0].matches(&CalcConfig::attack().with_condition(other, true)));
            assert!(!mods[0].matches(&CalcConfig::spell().with_condition(matching, true)));
            let shield = attack.with_skill_types(SkillTypes::NON_WEAPON_ATTACK);
            assert!(
                !mods[0].matches(&shield),
                "{text} must not apply to a shield attack"
            );
        }
    }
}

#[test]
fn final_static_loreweave_exclusivity_requires_its_paired_rarity_source() {
    let exclusion = "Your other Modifiers to Rarity of Items found do not apply";
    for value in ["84", "+84.5", "-12.5"] {
        let rarity = format!("{value}% increased Rarity of Items found");
        for separator in ["\n", " "] {
            let text = format!("{rarity}{separator}{exclusion}");
            let parsed = parse_mod(&text).unwrap();
            assert!(parsed.is_complete(), "{parsed:?}");
            assert_eq!(parsed.mods.len(), 2);
            let increase = &parsed.mods[0];
            assert_eq!(increase.name.as_str(), "LootRarity");
            assert_eq!(increase.mod_type, ModType::Inc);
            assert_eq!(increase.value, ModValue::Number(value.parse().unwrap()));
            let flag = &parsed.mods[1];
            assert_eq!(flag.name.as_str(), "LootRarityExclusive");
            assert_eq!(flag.mod_type, ModType::Flag);
            assert_eq!(flag.value, ModValue::Bool(true));
            for modifier in &parsed.mods {
                assert_eq!(modifier.source.as_deref(), Some(text.as_str()));
                assert!(modifier.tags.is_empty());
            }
            let mut db = ModDb::new();
            db.add_list(parsed.mods.clone());
            assert_eq!(
                db.sum(
                    ModType::Inc,
                    &CalcConfig::new(),
                    &[ModName::from("LootRarity")]
                ),
                value.parse::<f64>().unwrap()
            );
            assert!(db.flag(&CalcConfig::new(), "LootRarityExclusive"));
        }
        let ordinary = parse_mod(&rarity).unwrap();
        assert!(
            ordinary
                .mods
                .iter()
                .all(|m| m.name.as_str() != "LootRarityExclusive")
        );
    }
    let ordinary = parse_mod("84% increased Rarity of Items found").unwrap();
    assert!(ordinary.is_complete(), "{ordinary:?}");
    assert_eq!(ordinary.mods.len(), 1);
    assert_eq!(ordinary.mods[0].name.as_str(), "LootRarity");
    assert_eq!(ordinary.mods[0].mod_type, ModType::Inc);
    assert_eq!(ordinary.mods[0].value, ModValue::Number(84.0));
    let standalone = parse_mod(exclusion).unwrap();
    assert!(!standalone.is_complete(), "{standalone:?}");
    assert!(
        standalone
            .mods
            .iter()
            .all(|m| m.name.as_str() != "LootRarityExclusive")
    );
}

#[test]
fn final_static_crimson_assault_overrides_only_the_bleeding_base_duration() {
    for (text, duration) in [
        ("Base [Bleeding] Duration is 1 second", 1.0),
        ("Base Bleeding Duration is 2 seconds", 2.0),
        ("Base Bleeding Duration is 1.5 seconds", 1.5),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert!(parsed.is_complete(), "{parsed:?}");
        assert_eq!(parsed.mods.len(), 1);
        let modifier = &parsed.mods[0];
        assert_eq!(modifier.name.as_str(), "BaseBleedingDuration");
        assert_eq!(modifier.mod_type, ModType::Override);
        assert_eq!(modifier.value, ModValue::Number(duration));
        assert_eq!(modifier.source.as_deref(), Some(text));
        assert!(modifier.tags.is_empty());
    }
    let other_ailment = parse_mod("Base Ignite Duration is 1 second").unwrap();
    assert!(
        other_ailment
            .mods
            .iter()
            .all(|m| m.name.as_str() != "BaseBleedingDuration")
    );
}

#[test]
fn coordinated_static_watch_how_i_do_it_is_a_nested_ally_grant() {
    let first = "[Allies] in your [Presence] gain added [Attack] Damage equal";
    for value in [25.0, 12.5] {
        let second = format!("to {value}% of your main hand Weapon's damage");
        // combine_wrapped retries this exact pair; neither half is a full mod.
        assert!(!parse_mod(first).unwrap().is_complete());
        assert!(!parse_mod(&second).unwrap().is_complete());
        let parsed = parse_mod(&format!("{first} {second}")).unwrap();
        assert!(parsed.is_complete(), "{parsed:?}");
        assert_eq!(parsed.mods.len(), 1);
        let aura = &parsed.mods[0];
        assert_eq!(aura.name.as_str(), "ExtraAura");
        assert_eq!(aura.mod_type, ModType::List);
        assert!(aura.tags.is_empty()); // Allies includes non-Companion recipients.
        let ModValue::NestedMods(inner) = &aura.value else {
            panic!("expected an ally aura payload");
        };
        assert_eq!(inner.len(), 1);
        assert_eq!(inner[0].name.as_str(), "MainHandDamageToAllies");
        assert_eq!(inner[0].mod_type, ModType::Base);
        assert_eq!(inner[0].value, ModValue::Number(value));
        assert!(inner[0].tags.is_empty());
    }
}

#[test]
fn coordinated_static_companion_damage_retains_the_distinct_type_multiplier() {
    for each in ["each ", ""] {
        for value in [24.0, 24.5] {
            let text =
                format!("{value}% increased Damage per {each}different Companion in your Presence");
            let parsed = parse_mod(&text).unwrap();
            assert!(parsed.is_complete(), "{parsed:?}");
            assert_eq!(parsed.mods.len(), 1);
            let modifier = &parsed.mods[0];
            assert_eq!(modifier.name.as_str(), "Damage");
            assert_eq!(modifier.mod_type, ModType::Inc);
            assert_eq!(modifier.value, ModValue::Number(value));
            assert_eq!(
                modifier.tags,
                vec![ModTag::multiplier(
                    "DifferentCompanionsInPresence",
                    1.0,
                    None
                )]
            );
            assert_eq!(modifier.effective_number(&CalcConfig::new()), Some(0.0));
            let cfg = CalcConfig::new().with_multiplier("DifferentCompanionsInPresence", 2.0);
            assert_eq!(modifier.effective_number(&cfg), Some(value * 2.0));
        }
    }
}

#[test]
fn coordinated_static_resistances_retain_the_qualifying_equipped_item_multiplier() {
    for value in [10.0, 7.0, 7.5] {
        let text = format!(
            "+{value}% to Fire and Cold Resistances per Equipped Item with a Lightning Resistance Modifier"
        );
        let parsed = parse_mod(&text).unwrap();
        assert!(parsed.is_complete(), "{parsed:?}");
        assert_eq!(parsed.mods.len(), 2);
        for (modifier, name) in parsed.mods.iter().zip(["FireResistance", "ColdResistance"]) {
            assert_eq!(modifier.name.as_str(), name);
            assert_eq!(modifier.mod_type, ModType::Base);
            assert_eq!(modifier.value, ModValue::Number(value));
            assert_eq!(
                modifier.tags,
                vec![ModTag::multiplier(
                    "EquippedItemsWithLightningResistance",
                    1.0,
                    None
                )]
            );
            assert_eq!(modifier.effective_number(&CalcConfig::new()), Some(0.0));
            let cfg =
                CalcConfig::new().with_multiplier("EquippedItemsWithLightningResistance", 2.0);
            assert_eq!(modifier.effective_number(&cfg), Some(value * 2.0));
        }
    }
}

/// ModParser.lua:6904-6919: the MORE is capped across copies; PoBR
/// represents its active effect directly, without vendor's OVERRIDE indirection.
#[test]
fn doubled_form_caps_repeats_without_affecting_ordinary_more() {
    let parsed = parse_mod("Damage is Doubled").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    assert_eq!(parsed.mods.len(), 1);
    let more = &parsed.mods[0];
    assert_eq!(more.name.as_str(), "Damage");
    assert_eq!(more.mod_type, ModType::More);
    assert_eq!(more.value, ModValue::Number(100.0));
    assert!(more.tags.contains(&ModTag::GlobalLimit {
        value: 100.0,
        key: "DamageDoubledLimit".into(),
    }));

    let mut db = ModDb::new();
    db.add_list(parsed.mods.clone());
    db.add_list(parsed.mods);
    db.add_mod(pobr_calc::Modifier::number("Damage", ModType::More, 20.0));
    assert!((db.more(&CalcConfig::attack(), &[ModName::from("Damage")]) - 2.4).abs() < 1e-9);

    let conditional = parse_mod("Damage is Doubled while on Full Life").unwrap();
    assert_eq!(conditional.status, ParseStatus::Parsed, "{conditional:?}");
    assert!(
        conditional.mods[0]
            .tags
            .contains(&ModTag::condition("FullLife", false))
    );
    let mut scoped = ModDb::new();
    scoped.add_list(conditional.mods);
    assert_eq!(
        scoped.more(&CalcConfig::attack(), &[ModName::from("Damage")]),
        1.0
    );
    assert_eq!(
        scoped.more(
            &CalcConfig::attack().with_condition("FullLife", true),
            &[ModName::from("Damage")]
        ),
        2.0
    );
}

#[test]
fn immunity_forms_cover_statuses_and_reject_false_positives() {
    for (line, names) in [
        ("Immune to being Frozen", vec!["FreezeImmune"]),
        ("Immune to Bleeding", vec!["BleedImmune"]),
        (
            "Immune to Freeze and Chill",
            vec!["FreezeImmune", "ChillImmune"],
        ),
    ] {
        let outcome = parse_mod(line).unwrap();
        let actual: Vec<_> = outcome.mods.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(actual, names, "{line}");
        assert!(outcome.mods.iter().all(|m| m.mod_type == ModType::Flag));
    }
    assert!(
        parse_mod("Cannot be used manually")
            .unwrap()
            .mods
            .is_empty()
    );
}

#[test]
fn parses_increased_damage_with_condition_tag() {
    let outcome = parse_mod("20% increased Fire Damage while on Full Life").unwrap();

    assert_eq!(outcome.status, ParseStatus::Parsed);
    assert!(outcome.unparsed.is_none());
    assert_eq!(outcome.mods.len(), 1);

    let modifier = &outcome.mods[0];
    assert_eq!(modifier.name, ModName::from("FireDamage"));
    assert_eq!(modifier.mod_type, ModType::Inc);
    assert_eq!(modifier.value, ModValue::Number(20.0));
    assert!(
        modifier
            .tags
            .contains(&ModTag::condition("FullLife", false))
    );
}

#[test]
fn parses_reduced_as_negative_increased() {
    let outcome = parse_mod("15% reduced Attack Speed").unwrap();
    let modifier = &outcome.mods[0];

    assert_eq!(modifier.name, ModName::from("AttackSpeed"));
    assert_eq!(modifier.mod_type, ModType::Inc);
    assert_eq!(modifier.value, ModValue::Number(-15.0));
}

#[test]
fn parses_less_as_negative_more() {
    let outcome = parse_mod("10% less Physical Damage").unwrap();
    let modifier = &outcome.mods[0];

    assert_eq!(modifier.name, ModName::from("PhysicalDamage"));
    assert_eq!(modifier.mod_type, ModType::More);
    assert_eq!(modifier.value, ModValue::Number(-10.0));
}

#[test]
fn parses_flat_life_and_resistance_values() {
    let life = parse_mod("+50 to maximum Life").unwrap();
    let fire_res = parse_mod("+35% to Fire Resistance").unwrap();

    assert_eq!(life.mods[0].name, ModName::from("MaximumLife"));
    assert_eq!(life.mods[0].mod_type, ModType::Base);
    assert_eq!(life.mods[0].value, ModValue::Number(50.0));
    assert_eq!(fire_res.mods[0].name, ModName::from("FireResistance"));
    assert_eq!(fire_res.mods[0].value, ModValue::Number(35.0));
}

#[test]
fn parses_accuracy_and_defence_stats() {
    let accuracy = parse_mod("+300 to Accuracy Rating").unwrap();
    let armour = parse_mod("20% increased Armour").unwrap();
    let evasion = parse_mod("100% increased Evasion Rating").unwrap();
    let energy_shield = parse_mod("+50 to maximum Energy Shield").unwrap();

    assert_eq!(accuracy.mods[0].name, ModName::from("Accuracy"));
    assert_eq!(accuracy.mods[0].mod_type, ModType::Base);
    assert_eq!(accuracy.mods[0].value, ModValue::Number(300.0));
    assert_eq!(armour.mods[0].name, ModName::from("Armour"));
    assert_eq!(armour.mods[0].mod_type, ModType::Inc);
    assert_eq!(evasion.mods[0].name, ModName::from("Evasion"));
    assert_eq!(evasion.mods[0].mod_type, ModType::Inc);
    assert_eq!(energy_shield.mods[0].name, ModName::from("EnergyShield"));
    assert_eq!(energy_shield.mods[0].mod_type, ModType::Base);
}

/// "Critical Spell Damage Bonus" is the bonus of spells only, as "Attack
/// Critical Damage Bonus" is of attacks; the plain one is of every hit.
#[test]
fn critical_damage_bonus_keeps_its_scope() {
    let scoped = |line: &str| {
        let outcome = parse_mod(line).unwrap();
        assert_eq!(outcome.mods.len(), 1, "{line}");
        assert_eq!(
            outcome.mods[0].name,
            ModName::from("CriticalStrikeMultiplier"),
            "{line}"
        );
        outcome.mods[0].flags
    };
    assert_eq!(
        scoped("13% increased Critical Spell Damage Bonus"),
        ModFlags::SPELL
    );
    assert_eq!(
        scoped("13% increased Attack Critical Damage Bonus"),
        ModFlags::ATTACK
    );
    assert_eq!(
        scoped("13% increased Critical Damage Bonus"),
        ModFlags::NONE
    );
}

#[test]
fn parses_attack_preflag_and_damage_type() {
    let outcome = parse_mod("Attacks deal 25% increased Physical Damage").unwrap();
    let modifier = &outcome.mods[0];

    assert_eq!(modifier.name, ModName::from("PhysicalDamage"));
    assert_eq!(modifier.flags, ModFlags::ATTACK);
    assert!(
        modifier
            .tags
            .contains(&ModTag::DamageType(DamageType::Physical))
    );
}

#[test]
fn parses_multiplier_tag_with_limitless_charge_scaling() {
    let outcome = parse_mod("8% increased Damage per Power Charge").unwrap();
    let modifier = &outcome.mods[0];

    assert_eq!(modifier.name, ModName::from("Damage"));
    assert_eq!(modifier.mod_type, ModType::Inc);
    assert!(
        modifier
            .tags
            .contains(&ModTag::multiplier("PowerCharge", 1.0, None))
    );
}

#[test]
fn parses_per_resource_scaling_with_divisor() {
    use pobr_calc::CalcConfig;

    // `+N to <stat> per M <resource>` parses to a plain stat mod + Multiplier{var, div=M}
    // tag (PoB2's PerStat).
    let outcome = parse_mod("+2 to Armour per 1 Spirit").unwrap();
    let modifier = &outcome.mods[0];
    assert_eq!(modifier.name, ModName::from("Armour"));
    assert_eq!(modifier.mod_type, ModType::Base);
    assert!(
        modifier
            .tags
            .contains(&ModTag::multiplier("Spirit", 1.0, None))
    );
    // effective_number expands via cfg.multipliers[Spirit] / div: 336 Spirit -> 2 * 336 = 672.
    let cfg = CalcConfig::new().with_multiplier("Spirit", 336.0);
    assert_eq!(modifier.effective_number(&cfg), Some(672.0));
}

#[test]
fn parses_per_n_attribute_scaling() {
    use pobr_calc::CalcConfig;

    // `per 10 Intelligence` -> div=10: 100 Int -> 5 * (100/10) = 50.
    let outcome = parse_mod("+5 to maximum Mana per 10 Intelligence").unwrap();
    let modifier = &outcome.mods[0];
    assert_eq!(modifier.name, ModName::from("MaximumMana"));
    assert!(
        modifier
            .tags
            .contains(&ModTag::multiplier("Intelligence", 10.0, None))
    );
    let cfg = CalcConfig::new().with_multiplier("Intelligence", 100.0);
    assert_eq!(modifier.effective_number(&cfg), Some(50.0));
}

#[test]
fn parses_per_resource_without_divisor() {
    // `per Strength` (no number) -> div=1.
    let outcome = parse_mod("+1 to Accuracy per Strength").unwrap();
    let modifier = &outcome.mods[0];
    assert_eq!(modifier.name, ModName::from("Accuracy"));
    assert!(
        modifier
            .tags
            .contains(&ModTag::multiplier("Strength", 1.0, None))
    );
}

#[test]
fn unsupported_text_returns_no_mods_and_original_line() {
    let outcome = parse_mod("Mirrored").unwrap();

    assert_eq!(outcome.status, ParseStatus::Unsupported);
    assert!(outcome.mods.is_empty());
    assert_eq!(outcome.unparsed.as_deref(), Some("Mirrored"));
}

#[test]
fn imported_scalar_wording_matches_canonical_semantics() {
    for (current, canonical) in [
        (
            "14% increased Item Rarity",
            "14% increased Rarity of Items found",
        ),
        (
            "14% reduced Item Rarity",
            "14% reduced Rarity of Items found",
        ),
        (
            "Projectiles move at 4% increased Speed",
            "4% increased Projectile Speed",
        ),
        (
            "Projectiles move at 4% reduced Speed",
            "4% reduced Projectile Speed",
        ),
    ] {
        let mut current = parse_mod(current).unwrap();
        let mut canonical = parse_mod(canonical).unwrap();
        assert_eq!(current.status, ParseStatus::Parsed);
        assert!(current.unparsed.is_none());
        assert_eq!(canonical.status, ParseStatus::Parsed);
        assert!(canonical.unparsed.is_none());
        for modifier in current.mods.iter_mut().chain(&mut canonical.mods) {
            modifier.source = None;
        }
        assert_eq!(current.mods, canonical.mods);
    }
    let fractional = parse_mod("Projectiles move at 4.5% reduced Speed").unwrap();
    assert_eq!(fractional.status, ParseStatus::Parsed);
    assert!(fractional.unparsed.is_none());
    assert_eq!(fractional.mods.len(), 1);
    assert_eq!(fractional.mods[0].value, ModValue::Number(-4.5));
    let scoped =
        parse_mod("Projectiles move at 4% increased Speed if a Mystery Buff is active").unwrap();
    assert!(scoped.status != ParseStatus::Parsed || scoped.unparsed.is_some());
}

#[test]
fn unknown_text_is_unsupported_with_original_line() {
    // The engine never errors on unrecognized lines -- the whole line becomes
    // Unsupported, with the original text preserved in unparsed.
    let outcome = parse_mod("this line is not a known modifier").unwrap();

    assert_eq!(outcome.status, ParseStatus::Unsupported);
    assert!(outcome.mods.is_empty());
    assert_eq!(
        outcome.unparsed.as_deref(),
        Some("this line is not a known modifier")
    );
}

#[test]
fn cache_returns_hits_and_stores_successful_outcomes() {
    let mut cache = ModCache::new();

    let first = cache
        .parse_or_insert_with_ctx("20% increased Fire Damage", crate::support::ctx())
        .unwrap();
    let second = cache
        .parse_or_insert_with_ctx("20% increased Fire Damage", crate::support::ctx())
        .unwrap();

    assert_eq!(cache.len(), 1);
    assert_eq!(first, second);
    assert_eq!(second.status, ParseStatus::Parsed);
}

#[test]
fn cache_keeps_unsupported_outcomes_for_stable_diffs() {
    let mut cache = ModCache::new();

    let outcome = cache
        .parse_or_insert_with_ctx("Mirrored", crate::support::ctx())
        .unwrap();

    assert_eq!(
        outcome,
        ParseOutcome {
            mods: Vec::new(),
            status: ParseStatus::Unsupported,
            unparsed: Some("Mirrored".into()),
            special_meta: None,
        }
    );
    assert_eq!(cache.len(), 1);
}

#[test]
fn parses_adds_range_damage_to_two_base_mods() {
    let outcome = parse_mod("Adds 1 to 356 Lightning Damage").unwrap();
    assert_eq!(outcome.status, ParseStatus::Parsed);
    assert_eq!(outcome.mods.len(), 2, "range adds two mods (min + max)");

    let min = &outcome.mods[0];
    assert_eq!(min.name, ModName::from("LightningDamageMin"));
    assert_eq!(min.mod_type, ModType::Base);
    assert_eq!(min.value, ModValue::Number(1.0));

    let max = &outcome.mods[1];
    assert_eq!(max.name, ModName::from("LightningDamageMax"));
    assert_eq!(max.value, ModValue::Number(356.0));
}

#[test]
fn parses_adds_damage_to_attacks_with_flag() {
    let outcome = parse_mod("Adds 27 to 39 Fire Damage to Attacks").unwrap();
    assert_eq!(outcome.status, ParseStatus::Parsed);
    assert_eq!(outcome.mods.len(), 2);
    assert_eq!(outcome.mods[0].name, ModName::from("FireDamageMin"));
    assert!(
        outcome.mods[0].flags.intersects(ModFlags::ATTACK),
        "'to Attacks' should set the Attack flag"
    );
}

/// The passive tree words the skills Ascendancy notables grant with a style:
/// "Grants Skill: <underline>{Sorcery Ward}" reads as "Grants Skill: Sorcery
/// Ward".
#[test]
fn strips_the_style_markup_of_granted_skills() {
    let o = parse_mod("Grants Skill: <underline>{Sorcery Ward}").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed, "{o:?}");
    assert!(
        o.mods
            .iter()
            .any(|m| m.name == ModName::from("Condition:SorceryWard")),
        "{:?}",
        o.mods
    );
    // A `<` that is not a style stays part of the line.
    let o = parse_mod("Grants Skill: <underline Sorcery Ward").unwrap();
    assert_ne!(o.status, ParseStatus::Parsed);
}

#[test]
fn strips_pob_bracket_markup() {
    // [internal|display] -> display name; expands compounds and aggregates.
    let o = parse_mod("15% increased [Evasion|Evasion Rating]").unwrap();
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("Evasion"));
    assert_eq!(o.mods[0].mod_type, ModType::Inc);

    let o = parse_mod("12% increased [ElementalDamage|Elemental] Damage with [Attack|Attacks]")
        .unwrap();
    assert_eq!(o.mods[0].name, ModName::from("ElementalDamage"));

    // `any attribute` (the tree's pick-one-of-three attribute node) is not expanded
    // here -- the player's choice gets rewritten to a concrete attribute by
    // AttributeOverride during tree collection, before parsing. The "no net
    // contribution" shape varies by data version: older rules leave a residue
    // (dropped whole-line by the production gate), the 4.5.4.3 vendor rules
    // recognize the whole line as zero mods. Both are net-equivalent, so we only
    // assert the version-independent invariant: either zero mods or a residue,
    // never a concrete attribute mod.
    let o = parse_mod("+5 to any [Attributes|Attribute]").unwrap();
    assert!(
        o.mods.is_empty() || o.unparsed.is_some(),
        "the 'any attribute' source text must not produce a net contribution (zero mods, or a discarded residue): {:?}",
        o.mods
    );
    for attr in ["Strength", "Dexterity", "Intelligence"] {
        assert!(
            o.mods.iter().all(|m| m.name != ModName::from(attr)),
            "'any attribute' should not directly contribute to attribute {attr}"
        );
    }
    let o = parse_mod("+10 to all Attributes").unwrap();
    assert_eq!(o.mods.len(), 3, "all attributes → str/dex/int");
}

#[test]
fn parses_conversion_and_gain_as_extra() {
    let o = parse_mod("100% of Fire Damage Converted to Lightning Damage").unwrap();
    assert_eq!(
        o.mods[0].name,
        ModName::from("FireDamageConvertToLightning")
    );
    assert_eq!(o.mods[0].value, ModValue::Number(100.0));

    let o = parse_mod("Gain 13% of Damage as Extra Chaos Damage").unwrap();
    assert_eq!(o.mods[0].name, ModName::from("DamageGainAsChaos"));

    let o = parse_mod("Gain 5% of Damage as Extra Damage of all Elements").unwrap();
    assert_eq!(o.mods.len(), 3, "all elements → fire/cold/lightning");
}

/// Multi-source combined converted-to (vendor ModParser.lua:2405-2409 specialModList).
/// The generic suffix path only consumes the lightning branch and leaves a
/// `Physical, Cold and` residue -- the special channel must consume the whole
/// line and produce one ConvertToFire BASE mod per source.
#[test]
fn parses_multi_source_converted_to_fire() {
    let o =
        parse_mod("30% of Physical, Cold and Lightning Damage Converted to Fire Damage").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert!(
        o.unparsed.is_none(),
        "the whole line must be fully consumed, no residue"
    );
    assert_eq!(o.mods.len(), 3);
    for src in ["Physical", "Lightning", "Cold"] {
        let m = o
            .mods
            .iter()
            .find(|m| m.name == ModName::from(format!("{src}DamageConvertToFire")))
            .unwrap_or_else(|| panic!("missing {src}DamageConvertToFire"));
        assert_eq!(m.mod_type, ModType::Base);
        assert_eq!(m.value, ModValue::Number(30.0));
    }
}

/// Whole-line converted-to with no explicit number (vendor ModParser.lua:2410-2414):
/// all three elements get 100.
#[test]
fn parses_all_elemental_converted_to_chaos() {
    let o = parse_mod("All Elemental Damage Converted to Chaos Damage").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert!(o.unparsed.is_none());
    assert_eq!(o.mods.len(), 3);
    for src in ["Cold", "Fire", "Lightning"] {
        let m = o
            .mods
            .iter()
            .find(|m| m.name == ModName::from(format!("{src}DamageConvertToChaos")))
            .unwrap_or_else(|| panic!("missing {src}DamageConvertToChaos"));
        assert_eq!(m.value, ModValue::Number(100.0));
    }
}

/// Generic "damage taken as" form (modNameList `<src> damage taken` + suffixTypes
/// `as <dst> damage`; consumed by calc/taken.rs as `<Src>DamageTakenAs<Dst>`).
/// Pins down that the whole line gets consumed with no residue.
#[test]
fn parses_generic_damage_taken_as() {
    let o = parse_mod("5% of Physical Damage taken as Fire Damage").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert!(o.unparsed.is_none());
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("PhysicalDamageTakenAsFire"));
    assert_eq!(o.mods[0].mod_type, ModType::Base);
    assert_eq!(o.mods[0].value, ModValue::Number(5.0));

    let o = parse_mod("10% of Physical Damage from Hits taken as Cold Damage").unwrap();
    assert!(o.unparsed.is_none());
    assert_eq!(
        o.mods[0].name,
        ModName::from("PhysicalDamageFromHitsTakenAsCold")
    );
}

/// Bare-target taken-as (vendor ModParser.lua:5655-5656 specialModList): suffixTypes
/// has no bare `as lightning` entry, so the generic path would wrongly produce
/// `<Src>DamageTaken BASE` plus a leftover `as Lightning` -- the special channel
/// must take over.
#[test]
fn parses_bare_target_taken_as_lightning() {
    for (src, text) in [
        ("Cold", "30% of Cold Damage taken as Lightning"),
        ("Fire", "30% of Fire Damage taken as Lightning"),
    ] {
        let o = parse_mod(text).unwrap();
        assert_eq!(o.status, ParseStatus::Parsed);
        assert!(
            o.unparsed.is_none(),
            "{text}: the whole line must be fully consumed"
        );
        assert_eq!(o.mods.len(), 1);
        assert_eq!(
            o.mods[0].name,
            ModName::from(format!("{src}DamageTakenAsLightning"))
        );
        assert_eq!(o.mods[0].value, ModValue::Number(30.0));
    }
}

/// Flask dual-source taken-as (vendor ModParser.lua:5657-5660): fire and lightning
/// each produce one FromHitsTakenAsCold mod, carrying `Condition: UsingFlask`.
#[test]
fn parses_flask_fire_lightning_from_hits_taken_as_cold() {
    let o =
        parse_mod("20% of Fire and Lightning Damage from Hits taken as Cold Damage during Effect")
            .unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert!(o.unparsed.is_none());
    assert_eq!(o.mods.len(), 2);
    for src in ["Fire", "Lightning"] {
        let m = o
            .mods
            .iter()
            .find(|m| m.name == ModName::from(format!("{src}DamageFromHitsTakenAsCold")))
            .unwrap_or_else(|| panic!("missing {src}DamageFromHitsTakenAsCold"));
        assert_eq!(m.value, ModValue::Number(20.0));
        assert!(
            m.tags.contains(&ModTag::condition("UsingFlask", false)),
            "{src}: missing UsingFlask condition"
        );
    }
}

/// Game stat `local_flask_damage_taken_goes_to_life_over_4_seconds_%_during_effect`:
/// the line is one Life recoup mod gated on an active flask. The generic path read it
/// as `DamageTaken` BASE 29 and left "Recouped as Life" unparsed.
#[test]
fn flask_damage_taken_recouped_as_life_is_life_recoup() {
    for text in [
        "29% of Damage taken during effect Recouped as Life",
        "21% of Damage taken during flask effect Recouped as Life",
    ] {
        let o = parse_mod(text).unwrap();
        assert_eq!(o.status, ParseStatus::Parsed, "{text}");
        assert!(o.unparsed.is_none(), "{text}: {:?}", o.unparsed);
        assert_eq!(o.mods.len(), 1, "{text}");
        let m = &o.mods[0];
        assert_eq!(m.name, ModName::from("LifeRecoup"), "{text}");
        assert!(
            !o.mods
                .iter()
                .any(|m| m.name == ModName::from("DamageTaken")),
            "{text}: no flat damage taken"
        );
        assert!(
            m.tags.contains(&ModTag::condition("UsingFlask", false)),
            "{text}: missing UsingFlask condition"
        );
    }
    let o = parse_mod("29% of Damage taken during effect Recouped as Life").unwrap();
    assert_eq!(o.mods[0].value, ModValue::Number(29.0));
}

/// Game stats `local_flask_amount_to_recover_+%_when_on_low_mana` / `_on_low_life`: "1% more
/// Recovery if used while on Low Mana". The extracted phrase table read it as a MORE on
/// `FlaskLifeRecoveryLowLife` with "if used" left over, so nothing consumed it.
#[test]
fn flask_more_recovery_if_used_on_low_pool_is_a_conditional_more() {
    for (text, condition) in [
        ("88% more Recovery if used while on Low Mana", "LowMana"),
        ("88% more Recovery if used while on Low Life", "LowLife"),
    ] {
        let o = parse_mod(text).unwrap();
        assert_eq!(o.status, ParseStatus::Parsed, "{text}");
        assert!(o.unparsed.is_none(), "{text}: {:?}", o.unparsed);
        assert_eq!(o.mods.len(), 1, "{text}: {:?}", o.mods);
        let m = &o.mods[0];
        assert_eq!(m.name, ModName::from("FlaskRecovery"), "{text}");
        assert_eq!(m.mod_type, ModType::More, "{text}");
        assert_eq!(m.value, ModValue::Number(88.0), "{text}");
        assert!(
            m.tags.contains(&ModTag::condition(condition, false)),
            "{text}: missing {condition} condition"
        );
    }
}

/// Game stats `local_flask_removes_%_of_life_recovery_from_mana_on_use` /
/// `..._mana_recovery_from_life_on_use`: the flask keeps its recovery and the other resource
/// pays a share of it per use. The extracted phrase table read the line as -15 `FlaskRecovery`
/// (the flask's own recovery) with "% of  from Mana when used" left over. Each direction now
/// stores its own utility property (read per slot as `Flask<N>ManaRemovedOnUse` /
/// `Flask<N>LifeRemovedOnUse`), so a Life flask line never feeds the Mana-flask property.
#[test]
fn flask_removes_recovery_from_the_other_resource_stores_its_own_property() {
    for (text, entry, name) in [
        (
            "Removes 15% of Life Recovered from Mana when used",
            "flask_removes_life_recovery_from_mana_on_use",
            "UtilityLifeRecoveryRemovedFromMana",
        ),
        (
            "Removes 15% of Mana Recovered from Life when used",
            "flask_removes_mana_recovery_from_life_on_use",
            "UtilityManaRecoveryRemovedFromLife",
        ),
    ] {
        let o = parse_mod(text).unwrap();
        assert_eq!(o.status, ParseStatus::Parsed, "{text}");
        assert!(o.unparsed.is_none(), "{text}: {:?}", o.unparsed);
        assert_eq!(o.mods.len(), 1, "{text}: {:?}", o.mods);
        let m = &o.mods[0];
        assert_eq!(m.name, ModName::from(name), "{text}");
        assert_eq!(m.mod_type, ModType::Base, "{text}");
        assert_eq!(m.value, ModValue::Number(15.0), "{text}");
        let meta = o.special_meta.unwrap();
        assert_eq!(meta.entry_id, entry, "{text}");
        assert!(!meta.no_effect, "{text}");
    }
}

/// Charm stat `charm_x%_of_chaos_damage_from_hits_prevented_recouped_as_life_and_mana_during_
/// effect` (Forsaken Bangle). The extracted phrase table read it as +50 `ChaosDamage` with
/// "you prevent when Hit Recouped as Life and Mana" left over. The line now stores the same
/// percentage as Life and as Mana prevented-damage recoup; the charm and flask path strips
/// " during effect" before parsing, so both spellings must match.
#[test]
fn charm_chaos_damage_prevented_recouped_as_life_and_mana_stores_both_resources() {
    for text in [
        "50% of Chaos damage you prevent when Hit Recouped as Life and Mana during effect",
        "50% of Chaos damage you prevent when Hit Recouped as Life and Mana",
    ] {
        let o = parse_mod(text).unwrap();
        assert_eq!(o.status, ParseStatus::Parsed, "{text}");
        assert!(o.unparsed.is_none(), "{text}: {:?}", o.unparsed);
        let mut names: Vec<_> = o.mods.iter().map(|m| m.name.to_string()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "ChaosDamagePreventedLifeRecoup",
                "ChaosDamagePreventedManaRecoup"
            ],
            "{text}"
        );
        for m in &o.mods {
            assert_eq!(m.mod_type, ModType::Base, "{text}");
            assert_eq!(m.value, ModValue::Number(50.0), "{text}");
        }
        let meta = o.special_meta.unwrap();
        assert_eq!(
            meta.entry_id, "charm_chaos_damage_prevented_recouped_as_life_and_mana",
            "{text}"
        );
        assert!(!meta.no_effect, "{text}");
    }
}

/// Random element damage taken (vendor ModParser.lua:5661-5665): AVERAGE splits the
/// value three ways (num/3). Real-world corpus text (`5% of Physical Damage from Hits
/// taken as Damage of a Random Element`) regressed to `PhysicalDamageFromHitsTaken
/// BASE 5` plus a residue after the legacy path was removed.
#[test]
fn parses_phys_from_hits_taken_as_random_element() {
    let o = parse_mod(
        "5% of [Physical] Damage from [HitDamage|Hits] taken as Damage of a Random [ElementalDamage|Element]",
    )
    .unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert!(o.unparsed.is_none());
    assert_eq!(o.mods.len(), 3);
    for dst in ["Fire", "Cold", "Lightning"] {
        let m = o
            .mods
            .iter()
            .find(|m| m.name == ModName::from(format!("PhysicalDamageFromHitsTakenAs{dst}")))
            .unwrap_or_else(|| panic!("missing PhysicalDamageFromHitsTakenAs{dst}"));
        assert_eq!(m.value, ModValue::Number(5.0 / 3.0));
    }
}

/// Aggregated-source gain-as (vendor ModParser.lua:702 `["elemental damage"] =
/// "ElementalDamage"` + suffix table `:6173` -> `ElementalDamageGainAsCold`; verified
/// via ModCache against `Gain 10% of Elemental Damage as Extra Cold Damage`; matches
/// the druid-oracle ember-fusillade Storm Bane/Blood Barrier mods).
#[test]
fn parses_elemental_source_gain_as_extra() {
    let o = parse_mod("Gain 16% of Elemental Damage as Extra Cold Damage").unwrap();
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("ElementalDamageGainAsCold"));
    assert_eq!(o.mods[0].mod_type, ModType::Base);
    assert_eq!(o.mods[0].value, ModValue::Number(16.0));
}

/// Random-element gain-as tier (vendor ModParser.lua:6182 `["as extra damage of a
/// random element"] = "GainAsRandom"`; ModCache.lua:5257 `Gain 5% of Damage as Extra
/// Damage of a random Element` -> `DamageGainAsRandom BASE 5`; consumed by
/// CalcOffence.lua:1175-1200's physMode expansion).
#[test]
fn parses_random_element_gain_as() {
    let o = parse_mod("Gain 5% of Damage as Extra Damage of a random Element").unwrap();
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("DamageGainAsRandom"));
    assert_eq!(o.mods[0].value, ModValue::Number(5.0));

    // Weapon-phys variant (ModParser.lua:3691 `gain N% of physical damage as extra
    // damage of a random element` -> PhysicalDamageGainAsRandom).
    let o = parse_mod("Gain 10% of Physical Damage as Extra Damage of a random Element").unwrap();
    assert_eq!(o.mods[0].name, ModName::from("PhysicalDamageGainAsRandom"));
}

/// Per-curse scaling suffix (vendor ModParser.lua:1507-1510 -> `Multiplier:CurseOnEnemy`,
/// multiplier = `#curseSlots` per CalcPerform.lua:2969); witch-blood-mage's Liminal Coil
/// mod `Spell Hits Gain 30% of Damage as Extra Physical Damage per Curse on target` ->
/// raw 30 x 5 curses = 150, matching vendor's measured value.
#[test]
fn parses_gain_as_per_curse_with_spell_hits_prefix() {
    let o = parse_mod("Spell Hits Gain 30% of Damage as Extra Physical Damage per Curse on target")
        .unwrap();
    assert_eq!(o.mods.len(), 1);
    let m = &o.mods[0];
    assert_eq!(m.name, ModName::from("DamageGainAsPhysical"));
    assert_eq!(m.mod_type, ModType::Base);
    assert_eq!(m.value, ModValue::Number(30.0));
    // vendor `^spell hits [ghd][ae][iva][eln] ` -> flags=Hit, keywordFlags=Spell
    // (ModParser.lua:1273); PoBR has no separate Spell keyword bit, so this collapses
    // to the equivalent HIT|SPELL ModFlags.
    assert_eq!(m.flags, ModFlags::HIT | ModFlags::SPELL);
    assert!(
        m.tags
            .iter()
            .any(|t| matches!(t, ModTag::Multiplier { var, .. } if var == "CurseOnEnemy")),
        "should carry a Multiplier:CurseOnEnemy tag"
    );

    // Multiplier evaluation: 5 curse slots -> 30 x 5 = 150 (pinned to the vendor witch
    // oracle value).
    let cfg = CalcConfig::new()
        .with_flags(ModFlags::HIT | ModFlags::SPELL)
        .with_multiplier("CurseOnEnemy", 5.0);
    assert_eq!(m.effective_number(&cfg), Some(150.0));
}

/// Per-different-grenade suffix (vendor ModParser.lua:1528 ->
/// `Multiplier:DifferentGrenadeFired`, limitVar=GrenadeTypes); mercenary's
/// Demolitionist tree node `Gain 4% of Damage as Extra Fire Damage for every
/// different Grenade fired in the past 8 seconds`.
#[test]
fn parses_gain_as_per_different_grenade_fired() {
    let o = parse_mod(
        "Gain 4% of Damage as Extra Fire Damage for every different Grenade fired in the past 8 seconds",
    )
    .unwrap();
    assert_eq!(o.mods.len(), 1);
    let m = &o.mods[0];
    assert_eq!(m.name, ModName::from("DamageGainAsFire"));
    assert_eq!(m.value, ModValue::Number(4.0));
    assert!(
        m.tags.iter().any(|t| matches!(
            t,
            ModTag::Multiplier { var, limit_var: Some(lv), .. }
                if var == "DifferentGrenadeFired" && lv == "GrenadeTypes"
        )),
        "should carry a Multiplier:DifferentGrenadeFired (limitVar=GrenadeTypes) tag"
    );
}

#[test]
fn parses_against_rarity_conditions() {
    // "against Rare or Unique Enemies" is a conditional damage bonus (set true via
    // cfg when computing DPS against a boss).
    let o = parse_mod("50% increased Attack Damage against Rare or Unique Enemies").unwrap();
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("AttackDamage"));
    assert_eq!(o.mods[0].mod_type, ModType::Inc);
    assert!(
        o.mods[0]
            .tags
            .iter()
            .any(|t| matches!(t, ModTag::Condition { var, .. } if var == "RareOrUnique")),
        "should carry RareOrUnique condition tag"
    );
}

#[test]
fn parses_compound_attack_and_cast_speed_to_two_mods() {
    let outcome = parse_mod("8% increased Attack and Cast Speed").unwrap();
    assert_eq!(outcome.status, ParseStatus::Parsed);
    let names: Vec<_> = outcome.mods.iter().map(|m| m.name.clone()).collect();
    assert!(names.contains(&ModName::from("AttackSpeed")));
    assert!(names.contains(&ModName::from("CastSpeed")));
    for m in &outcome.mods {
        assert_eq!(m.mod_type, ModType::Inc);
        assert_eq!(m.value, ModValue::Number(8.0));
    }
}

#[test]
fn parses_weapon_type_attack_speed_as_condition() {
    let outcome = parse_mod("3% increased Attack Speed with Quarterstaves").unwrap();
    let m = &outcome.mods[0];
    assert_eq!(m.name, ModName::from("AttackSpeed"));
    assert_eq!(m.mod_type, ModType::Inc);
    assert!(
        m.tags
            .iter()
            .any(|t| matches!(t, ModTag::Condition { var, .. } if var == "UsingQuarterstaff")),
        "weapon-type attack speed should carry UsingQuarterstaff condition"
    );
}

#[test]
fn parses_compound_dual_type_resistance_to_two_mods() {
    // PoB2 ModParser modNameList: `fire and chaos resistances` -> fire resistance +
    // chaos resistance.
    let o = parse_mod("+13% to Fire and Chaos Resistances").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    let names: Vec<_> = o.mods.iter().map(|m| m.name.clone()).collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&ModName::from("FireResistance")));
    assert!(names.contains(&ModName::from("ChaosResistance")));
    for m in &o.mods {
        assert_eq!(m.mod_type, ModType::Base);
        assert_eq!(m.value, ModValue::Number(13.0));
    }
}

#[test]
fn parses_all_resistances_including_chaos() {
    // `all resistances` (includes chaos) is distinct from `all elemental resistances`
    // (excludes chaos).
    let o = parse_mod("+10% to all Resistances").unwrap();
    let names: Vec<_> = o.mods.iter().map(|m| m.name.clone()).collect();
    assert_eq!(names.len(), 4);
    assert!(names.contains(&ModName::from("FireResistance")));
    assert!(names.contains(&ModName::from("ColdResistance")));
    assert!(names.contains(&ModName::from("LightningResistance")));
    assert!(names.contains(&ModName::from("ChaosResistance")));

    let elem = parse_mod("+10% to all Elemental Resistances").unwrap();
    assert_eq!(elem.mods.len(), 3, "elemental variant excludes chaos");
}

#[test]
fn strips_scope_suffix_for_spells_into_flag() {
    // The `... for Spells` suffix scope maps to the SPELL flag (leaving it unstripped
    // would break resolve_names).
    let o = parse_mod("+15% to Critical Hit Chance for Spells").unwrap();
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("CriticalStrikeChance"));
    assert!(o.mods[0].flags.intersects(ModFlags::SPELL));
    assert!(!o.mods[0].flags.intersects(ModFlags::ATTACK));
}

#[test]
fn strips_scope_prefix_attack_critical_into_flag() {
    // The `Attack Critical Hit Chance` prefix scope maps to the ATTACK flag.
    let o = parse_mod("8% increased Attack Critical Hit Chance").unwrap();
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("CriticalStrikeChance"));
    assert_eq!(o.mods[0].mod_type, ModType::Inc);
    assert!(o.mods[0].flags.intersects(ModFlags::ATTACK));
}

#[test]
fn maps_skill_speed_and_freeze_buildup_and_mana_regen() {
    assert_eq!(
        parse_mod("10% increased Skill Speed").unwrap().mods[0].name,
        ModName::from("SkillSpeed")
    );
    assert_eq!(
        parse_mod("20% increased Freeze Buildup").unwrap().mods[0].name,
        ModName::from("FreezeBuildup")
    );
    assert_eq!(
        parse_mod("15% increased Mana Regeneration Rate")
            .unwrap()
            .mods[0]
            .name,
        ModName::from("ManaRegen")
    );
}

#[test]
fn keystone_maximum_life_is_one_yields_override_and_ci_flag() {
    // Chaos Inoculation keystone: `Maximum Life is 1` -> MaximumLife OVERRIDE 1 +
    // ChaosInoculation flag.
    let o = parse_mod("Maximum Life is 1").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    let life = o
        .mods
        .iter()
        .find(|m| m.name == ModName::from("MaximumLife"))
        .expect("MaximumLife override present");
    assert_eq!(life.mod_type, ModType::Override);
    assert_eq!(life.value, ModValue::Number(1.0));
    assert!(
        o.mods
            .iter()
            .any(|m| m.name == ModName::from("ChaosInoculation") && m.mod_type == ModType::Flag),
        "CI flag should accompany the life override"
    );
}

#[test]
fn keystone_no_mana_yields_zero_override() {
    let o = parse_mod("You have no Mana").unwrap();
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("MaximumMana"));
    assert_eq!(o.mods[0].mod_type, ModType::Override);
    assert_eq!(o.mods[0].value, ModValue::Number(0.0));
}

#[test]
fn standalone_chaos_immunity_sets_the_chaos_immune_flag() {
    // Game stat `chaos_immunity` ("Provides Immunity to Chaos Damage"): the
    // same immunity Chaos Inoculation grants, read by `defence::chaos_immune`.
    let o = parse_mod("Immune to Chaos Damage").unwrap();
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("ChaosImmune"));
    assert_eq!(o.mods[0].mod_type, ModType::Flag);
}

#[test]
fn weapon_type_guard_keeps_damage_as_weapon_keyword_name() {
    // "damage with crossbows" must map to the weapon-class damage name CrossbowDamage
    // (keyword aggregation), not get misconverted by the weapon-type condition guard
    // into a generic Damage mod gated on UsingCrossbow (which would drop weapon damage).
    let outcome = parse_mod("20% increased Damage with Crossbows").unwrap();
    let m = &outcome.mods[0];
    assert_eq!(m.name, ModName::from("CrossbowDamage"));
    assert!(
        !m.tags.iter().any(|t| matches!(t, ModTag::Condition { .. })),
        "damage-with-weapon should not become a conditional mod"
    );
}

#[test]
fn archon_grants_are_scoped_buff_payloads() {
    // Game stat archon_grants_all_elemental_resistance_+%: the buff grants
    // resistance only while active, after its effect modifiers are applied.
    let outcome = parse_mod("Archon Buffs also grant +20% to all Elemental Resistances").unwrap();
    assert_eq!(outcome.status, ParseStatus::Parsed);
    assert_eq!(outcome.mods.len(), 1);
    assert_eq!(
        outcome.mods[0].name,
        ModName::from("ArchonElementalResistance")
    );
    assert_eq!(outcome.mods[0].value.as_number(), Some(20.0));
}

#[test]
fn parses_increased_armour_from_equipped_body_armour_as_slot_tag() {
    // Titan's `80% increased Armour from Equipped Body Armour`: the slot clause is
    // stripped off, yielding a plain Armour INC mod + SlotName("bodyarmour") tag
    // (per-slot defence aggregation applies it to that slot).
    let outcome = parse_mod("80% increased Armour from Equipped Body Armour").unwrap();
    assert_eq!(outcome.status, ParseStatus::Parsed);
    assert_eq!(outcome.mods.len(), 1);
    let m = &outcome.mods[0];
    assert_eq!(m.name, ModName::from("Armour"));
    assert_eq!(m.mod_type, ModType::Inc);
    assert_eq!(m.value, ModValue::Number(80.0));
    assert!(
        m.tags
            .iter()
            .any(|t| matches!(t, ModTag::SlotName(s) if s == "bodyarmour")),
        "expected SlotName(bodyarmour) tag, got {:?}",
        m.tags
    );
    assert_eq!(m.slot_name(), Some("bodyarmour"));
}

#[test]
fn parses_energy_shield_from_equipped_focus_as_weapon2_slot() {
    // Focus (offhand caster weapon) lives in the weapon2 slot: `44% increased Energy
    // Shield from Equipped Focus` -> EnergyShield INC + SlotName("weapon2").
    let outcome = parse_mod("44% increased Energy Shield from Equipped Focus").unwrap();
    assert_eq!(outcome.status, ParseStatus::Parsed);
    let m = &outcome.mods[0];
    assert_eq!(m.name, ModName::from("EnergyShield"));
    assert_eq!(m.slot_name(), Some("weapon2"));
}

#[test]
fn parses_more_armour_from_equipped_body_armour_as_slot_more() {
    // `50% more Armour from Equipped Body Armour` -> Armour MORE + SlotName(bodyarmour).
    let outcome = parse_mod("50% more Armour from Equipped Body Armour").unwrap();
    let m = &outcome.mods[0];
    assert_eq!(m.mod_type, ModType::More);
    assert_eq!(m.slot_name(), Some("bodyarmour"));
}

#[test]
fn slot_tag_is_transparent_to_normal_sum_but_scoped_in_per_slot() {
    use pobr_calc::{CalcConfig, ModDb, Modifier};
    let cfg = CalcConfig::default();
    let mut db = ModDb::new();
    // Global inc + slot-scoped base + slot-scoped inc.
    db.add_mod(Modifier::number("Armour", ModType::Inc, 100.0)); // global inc
    db.add_mod(
        Modifier::number("Armour", ModType::Base, 1000.0)
            .with_tag(ModTag::SlotName("bodyarmour".into())),
    );
    db.add_mod(
        Modifier::number("Armour", ModType::Inc, 80.0)
            .with_tag(ModTag::SlotName("bodyarmour".into())),
    );
    let names = [ModName::from("Armour")];
    // global_only excludes the slot-scoped inc.
    assert_eq!(db.sum_global_only(ModType::Inc, &cfg, &names), 100.0);
    // for_slot only picks up that slot's inc.
    assert_eq!(
        db.sum_for_slot(ModType::Inc, &cfg, &names, "bodyarmour"),
        80.0
    );
    // slot_bases retrieves that slot's base.
    assert_eq!(
        db.slot_bases(&cfg, "Armour"),
        vec![("bodyarmour".to_string(), 1000.0)]
    );
}

/// 01-03: PoB2's EvalMod applies `m_floor(base/div + 0.0001)` to Multiplier/PerStat
/// ratios, so non-integral resource counts must round down. `+5 ... per 10
/// Intelligence` at 95 Int -> floor(9.5)=9 -> 45 (not 47.5).
#[test]
fn per_stat_multiplier_floors_non_integral_count_like_pob2() {
    use pobr_calc::CalcConfig;

    let outcome = parse_mod("+5 to maximum Mana per 10 Intelligence").unwrap();
    let modifier = &outcome.mods[0];
    assert!(
        modifier
            .tags
            .contains(&ModTag::multiplier("Intelligence", 10.0, None))
    );
    // 95 Int -> floor(9.5 + 0.0001) = 9 -> 5 * 9 = 45.
    let cfg_non_integral = CalcConfig::new().with_multiplier("Intelligence", 95.0);
    assert_eq!(modifier.effective_number(&cfg_non_integral), Some(45.0));
    // 100 Int -> floor(10.0001) = 10 -> 50 (an exact multiple is unaffected by floor).
    let cfg_integral = CalcConfig::new().with_multiplier("Intelligence", 100.0);
    assert_eq!(modifier.effective_number(&cfg_integral), Some(50.0));
}

/// `Bonded: <mod>` rune mods are inactive by default -- the whole mod carries a
/// `CanUseBondedModifiers` condition (PoB2 ModParser `["^bonded: "]`), and only
/// activates via cfg when an enabling source grants the corresponding flag.
#[test]
fn bonded_prefix_gates_mod_behind_condition() {
    use pobr_calc::{CalcConfig, ModDb};

    let o = parse_mod("Bonded: +20 to maximum Mana").unwrap();
    assert_eq!(o.mods.len(), 1);
    let m = &o.mods[0];
    assert_eq!(m.name, ModName::from("MaximumMana"));
    assert!(
        m.tags.iter().any(|t| matches!(
            t,
            ModTag::Condition { var, negated: false, .. } if var == "CanUseBondedModifiers"
        )),
        "a Bonded mod must carry the CanUseBondedModifiers condition"
    );

    // Condition unset -> excluded from aggregation; set true -> takes effect.
    let mut db = ModDb::new();
    db.add_list(o.mods.clone());
    let off = CalcConfig::new();
    assert_eq!(
        db.sum(ModType::Base, &off, &[ModName::from("MaximumMana")]),
        0.0
    );
    let on = CalcConfig::new().with_condition("CanUseBondedModifiers", true);
    assert_eq!(
        db.sum(ModType::Base, &on, &[ModName::from("MaximumMana")]),
        20.0
    );
}

/// Bonded-enabling line (Druid Oracle ascendancy, ModParser.lua:3423-3424) ->
/// `Condition:CanUseBondedModifiers` FLAG (special `bonded_modifiers_enabler`).
/// Consumed at orchestration layer calc_orchestrator step 6d: session.has_flag ->
/// set_condition, which unlocks the `Bonded:`-prefixed mods tested above.
#[test]
fn bonded_enabler_line_grants_condition_flag() {
    let o = parse_mod("Gain the benefits of Bonded modifiers on Runes and Idols").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 1);
    assert_eq!(
        o.mods[0].name,
        ModName::from("Condition:CanUseBondedModifiers")
    );
    assert_eq!(o.mods[0].value, ModValue::Bool(true));
}

/// Belt implicit "Has N Charm Slot(s)" / tree "+N Charm Slot" -> `CharmLimit` BASE N
/// (vendor ModParser.lua:5453 `h?a?s? ?+?(%d+) charm slots?`). With no CharmLimit
/// source, env_finalize stage 3's charm budget is 0 (no charms take effect at all) --
/// this mod is the primary source that unlocks charms.
#[test]
fn charm_slots_implicit_parses_to_charm_limit_base() {
    for (text, expect) in [
        ("Has 2 Charm Slots", 2.0),
        ("Has 1 Charm Slot", 1.0),
        ("Has 3 Charm Slots", 3.0),
        ("+1 Charm Slot", 1.0),
        ("2 Charm Slots", 2.0),
    ] {
        let o = parse_mod(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(o.status, ParseStatus::Parsed, "{text}");
        assert_eq!(o.mods.len(), 1, "{text}");
        assert_eq!(o.mods[0].name, ModName::from("CharmLimit"), "{text}");
        assert_eq!(o.mods[0].mod_type, ModType::Base, "{text}");
        assert_eq!(o.mods[0].value, ModValue::Number(expect), "{text}");
    }
    // A non-charm-slot mod must not be mismatched.
    let o = parse_mod("Has 1 Abyssal Socket");
    assert!(
        o.is_err()
            || o.unwrap()
                .mods
                .iter()
                .all(|m| m.name != ModName::from("CharmLimit")),
        "a non-charm-slot mod should not produce CharmLimit"
    );
}

// commit-2 / switchover: weapon-suffix bit channel (dual-write of condition + weapon bits)

/// End-to-end parse -> match coverage for `with Maces` / `with One Handed Melee
/// Weapons` / `with Unarmed Attacks`.
mod weapon_bits_e2e {
    use super::*;
    use pobr_calc::CalcConfig;

    /// `with Maces`: dual-writes the MACE bit + UsingMace condition; matches cfg only
    /// when both the weapon bit and the condition are present.
    #[test]
    fn with_maces_parses_and_matches_per_weapon_bits() {
        let o = parse_mod("10% increased Attack Speed with Maces").unwrap();
        let m = &o.mods[0];
        assert!(m.tags.contains(&ModTag::condition("UsingMace", false)));
        assert!(m.flags.is_subset_of(ModFlags::MACE));
        assert_eq!(m.flags.bits(), ModFlags::MACE.bits());

        // cfg = wielding a one-handed mace (per the orchestration layer's
        // weapon_cfg_flags derivation) + UsingMace condition.
        let mace_cfg = CalcConfig::attack()
            .with_flags(
                ModFlags::ATTACK | ModFlags::weapon_flags("One Hand Mace", "Mace", true, true),
            )
            .with_condition("UsingMace", true);
        assert!(m.matches(&mace_cfg));

        // Wielding a bow: both the bit and condition channels consistently reject.
        let bow_cfg = CalcConfig::attack()
            .with_flags(ModFlags::ATTACK | ModFlags::weapon_flags("Bow", "Bow", false, false));
        assert!(!m.matches(&bow_cfg));
    }

    /// `with One Handed Melee Weapons`: Weapon1H|WeaponMelee bits (vendor :1017).
    #[test]
    fn with_one_handed_melee_weapons_matches_weapon_class_bits() {
        let o = parse_mod("8% increased Attack Speed with One Handed Melee Weapons").unwrap();
        let m = &o.mods[0];
        assert!(
            m.tags
                .contains(&ModTag::condition("UsingOneHandedMelee", false))
        );
        assert_eq!(
            m.flags.bits(),
            (ModFlags::WEAPON_1H | ModFlags::WEAPON_MELEE).bits()
        );

        let dagger_cfg = CalcConfig::attack()
            .with_flags(ModFlags::ATTACK | ModFlags::weapon_flags("Dagger", "Dagger", true, true))
            .with_condition("UsingOneHandedMelee", true);
        assert!(m.matches(&dagger_cfg));

        // Two-handed weapon: Weapon1H bit is absent -> rejected.
        let th_cfg = CalcConfig::attack()
            .with_flags(
                ModFlags::ATTACK | ModFlags::weapon_flags("Two Hand Mace", "Mace", false, true),
            )
            .with_condition("UsingOneHandedMelee", true);
        assert!(!m.matches(&th_cfg));
    }

    /// `with Unarmed Attacks`: UNARMED bit (vendor :1006; an always-present unlock
    /// phrase post-switchover).
    #[test]
    fn with_unarmed_attacks_matches_unarmed_bit() {
        let o = parse_mod("10% increased Attack Speed with Unarmed Attacks").unwrap();
        assert_eq!(o.status, ParseStatus::Parsed);
        let m = &o.mods[0];
        // The engine also carries the Hit scope bit (subset-match semantics
        // unchanged); what matters is that the UNARMED bit is present.
        assert!(ModFlags::UNARMED.is_subset_of(m.flags));

        // Unarmed (the empty-mainhand branch of the orchestration layer's
        // weapon_cfg_flags; production attack contexts always carry the HIT bit).
        let unarmed_cfg = CalcConfig::attack().with_flags(
            ModFlags::ATTACK
                | ModFlags::HIT
                | ModFlags::weapon_flags("None", "Unarmed", true, true),
        );
        assert!(m.matches(&unarmed_cfg));

        // Wielding a weapon -> UNARMED bit absent -> rejected.
        let mace_cfg = CalcConfig::attack().with_flags(
            ModFlags::ATTACK
                | ModFlags::HIT
                | ModFlags::weapon_flags("One Hand Mace", "Mace", true, true),
        );
        assert!(!m.matches(&mace_cfg));
    }
}

/// Curses ignoring the curse limit (vendor ModParser.lua:4275 -> `EnemyCurseLimit
/// BASE 99`; consumed as buff_pass slot budget DEFAULT 1 + sum, matching vendor
/// CalcPerform.lua:2832's formula); witch-blood-mage's Doedre's Undoing mod, vendor
/// measured EnemyCurseLimit = 100.
#[test]
fn parses_curses_ignore_curse_limit() {
    let o = parse_mod("Curses you inflict ignore Curse limit").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("EnemyCurseLimit"));
    assert_eq!(o.mods[0].mod_type, ModType::Base);
    assert_eq!(o.mods[0].value, ModValue::Number(99.0));
}

/// "N% increased Damage for each type of Elemental Ailment on Enemy" (The Taming,
/// vendor ModParser.lua:3798-3804) -> 5 Damage INC mods, each gated on a different
/// enemy-ailment condition (the `Enemy<X>` cfg key space, consistent with the
/// `against <X> enemies` suffix).
#[test]
fn parses_damage_per_elemental_ailment_type_on_enemy() {
    let o = parse_mod("21% increased Damage for each type of Elemental Ailment on Enemy").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 5);
    for m in &o.mods {
        assert_eq!(m.name, ModName::from("Damage"));
        assert_eq!(m.mod_type, ModType::Inc);
        assert_eq!(m.value, ModValue::Number(21.0));
    }
    let conds: Vec<_> = o.mods.iter().map(|m| m.tags[0].clone()).collect();
    for var in [
        "EnemyElectrocuted",
        "EnemyFrozen",
        "EnemyChilled",
        "EnemyIgnited",
        "EnemyShocked",
    ] {
        assert!(conds.contains(&ModTag::condition(var, false)), "{var}");
    }
    // Condition evaluation: Chilled + Ignited true (the twister config shape) -> 2
    // tiers active.
    let cfg = CalcConfig::attack()
        .with_condition("EnemyChilled", true)
        .with_condition("EnemyIgnited", true);
    let active = o.mods.iter().filter(|m| m.matches(&cfg)).count();
    assert_eq!(active, 2);
}

/// Companion-in-presence condition suffix (vendor ModParser.lua:1803 ->
/// CompanionInPresence).
#[test]
fn parses_damage_while_companion_in_presence() {
    let o = parse_mod("10% increased Damage while your [Companion] is in your [Presence]").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    let m = &o.mods[0];
    assert_eq!(m.name, ModName::from("Damage"));
    assert!(
        m.tags
            .contains(&ModTag::condition("CompanionInPresence", false))
    );
}

/// Arcane Surge condition suffix (vendor ModParser.lua:1817 -> AffectedByArcaneSurge).
#[test]
fn parses_spell_damage_while_you_have_arcane_surge() {
    let o =
        parse_mod("30% increased Spell Damage while you have [ArcaneSurge|Arcane Surge]").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    let m = &o.mods[0];
    assert_eq!(m.name, ModName::from("SpellDamage"));
    assert!(
        m.tags
            .contains(&ModTag::condition("AffectedByArcaneSurge", false))
    );
}

/// "N% chance to Gain Arcane Surge when you deal a Critical Hit" ->
/// `Condition:ArcaneSurge` FLAG (the vendor FLAG form ignores the chance value,
/// ModParser.lua:92/:4197; the trigger suffix :1902 -> CritRecently condition).
#[test]
fn parses_chance_to_gain_arcane_surge_on_crit() {
    let o = parse_mod(
        "10% chance to Gain [ArcaneSurgeDuration|Arcane Surge] when you deal a [Critical|Critical Hit]",
    )
    .unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 1);
    let m = &o.mods[0];
    assert_eq!(m.name, ModName::from("Condition:ArcaneSurge"));
    assert_eq!(m.mod_type, ModType::Flag);
    assert!(m.tags.contains(&ModTag::condition("CritRecently", false)));
}

/// "Damage with One Handed Weapons" (vendor ModParser.lua:1016 `bor(Weapon1H, Hit)`)
/// -> name=Damage + Weapon1H|Hit bits; matches when cfg carries the weapon bit
/// (one-handed spear) + HIT, rejects when the two-handed bit is absent.
#[test]
fn parses_damage_with_one_handed_weapons_bits() {
    let o = parse_mod("10% increased Damage with One Handed Weapons").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    let m = &o.mods[0];
    assert_eq!(m.name, ModName::from("Damage"));
    assert_eq!(m.flags.bits(), (ModFlags::WEAPON_1H | ModFlags::HIT).bits());

    let spear_cfg = CalcConfig::attack().with_flags(
        ModFlags::ATTACK | ModFlags::HIT | ModFlags::weapon_flags("Spear", "Spear", true, true),
    );
    assert!(m.matches(&spear_cfg));
    let th_cfg = CalcConfig::attack().with_flags(
        ModFlags::ATTACK
            | ModFlags::HIT
            | ModFlags::weapon_flags("Two Hand Mace", "Mace", false, true),
    );
    assert!(!m.matches(&th_cfg));

    // Two-handed variant (vendor :1018).
    let o2 = parse_mod("10% increased Damage with Two Handed Weapons").unwrap();
    assert_eq!(
        o2.mods[0].flags.bits(),
        (ModFlags::WEAPON_2H | ModFlags::HIT).bits()
    );
}

/// "Projectile Speed" name unlock (vendor ModName `ProjectileSpeed`) -- normally has
/// no direct consumer; feeds into the `ProjectileSpeedAppliesToProjectileDamage`
/// conversion (CalcOffence.lua:840-845).
#[test]
fn parses_projectile_speed_name() {
    let o = parse_mod("8% increased [Projectile] Speed").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods[0].name, ModName::from("ProjectileSpeed"));
    assert_eq!(o.mods[0].mod_type, ModType::Inc);
}

/// "N% increased [Exposure] Effect" (tree Exposure Effect notable = 10 /
/// Overexposure = 30) -> expands to three elements' `<El>ExposureEffect` INC
/// (vendor ModParser.lua:693 `["exposure effect"] = { "FireExposureEffect",
/// "ColdExposureEffect", "LightningExposureEffect" }`). Consumed by
/// `calc::reduce_enemy_exposure` (CalcPerform.lua:3223's player-effect INC on
/// exposure magnitude).
#[test]
fn parses_exposure_effect_to_three_elements() {
    let o = parse_mod("30% increased [Exposure] Effect").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 3);
    for (m, name) in o.mods.iter().zip([
        "FireExposureEffect",
        "ColdExposureEffect",
        "LightningExposureEffect",
    ]) {
        assert_eq!(m.name, ModName::from(name));
        assert_eq!(m.mod_type, ModType::Inc);
        assert_eq!(m.value, ModValue::Number(30.0));
    }
}

/// Single-element exposure effect (vendor ModParser.lua:690-692 `fire/cold/lightning
/// exposure effect`) -> a single `<El>ExposureEffect` mod.
#[test]
fn parses_single_element_exposure_effect() {
    let o = parse_mod("25% increased Cold Exposure Effect").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 1);
    assert_eq!(o.mods[0].name, ModName::from("ColdExposureEffect"));
    assert_eq!(o.mods[0].mod_type, ModType::Inc);
    assert_eq!(o.mods[0].value, ModValue::Number(25.0));
}

// Minion mod wrapping (engine MinionModifier LIST channel +
// extract_minion_modifier_entries consumer)

/// Combines engine parsing with MinionModifier extraction (mirrors the production
/// consumer path).
fn minion_entries(text: &str) -> Vec<pobr_calc::calc::minion::MinionModifierEntry> {
    let outcome = parse_mod(text).unwrap();
    pobr_calc::calc::minion::extract_minion_modifier_entries(&outcome.mods)
}

/// `Minions deal X% increased Damage` -> the inner `20% increased damage` parses to
/// Damage INC 20, wrapped as a MinionModifierEntry.
#[test]
fn parses_minion_increased_damage_wrapper() {
    let entries = minion_entries("Minions deal 20% increased Damage");
    assert_eq!(entries.len(), 1);
    let inner = &entries[0].inner;
    assert_eq!(inner.name, ModName::from("Damage"));
    assert_eq!(inner.mod_type, ModType::Inc);
    assert_eq!(inner.value, ModValue::Number(20.0));
    // minion_type=None -> applies to all minions.
    assert!(entries[0].minion_type.is_none());
}

/// `Minions have X% increased maximum Life` -> wraps a Life INC mod.
#[test]
fn parses_minion_increased_life_wrapper() {
    let entries = minion_entries("Minions have 30% increased maximum Life");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].inner.mod_type, ModType::Inc);
    assert_eq!(entries[0].inner.value, ModValue::Number(30.0));
}

/// Text without a `minions ` prefix -> no MinionModifier (player mods aren't
/// misclassified as minion mods).
#[test]
fn non_minion_text_yields_no_entries() {
    assert!(minion_entries("20% increased Fire Damage").is_empty());
    assert!(minion_entries("Minions ").is_empty()); // empty remainder
}

/// `Minions ...` with an unparsable remainder -> no entry (never produces an empty
/// entry).
#[test]
fn minion_unparsable_remainder_yields_no_entries() {
    assert!(minion_entries("Minions wibble wobble zorp").is_empty());
}

// wave2-defence: defence-side special mods (special_mods `wave2-defence` batch;
// backfilled as engine-form pins after the legacy-only coverage in
// mod_parser_m2_defence.rs was removed, matching vendor ModParser.lua's
// specialModList output)

/// Asserts the outcome is exactly a set of FLAG mods, in order.
fn assert_flags(text: &str, names: &[&str]) {
    let o = parse_mod(text).unwrap();
    assert_eq!(o.status, ParseStatus::Parsed, "{text}");
    assert_eq!(o.mods.len(), names.len(), "{text}: {:?}", o.mods);
    for (m, name) in o.mods.iter().zip(names) {
        assert_eq!(m.name, ModName::from(*name), "{text}");
        assert_eq!(m.mod_type, ModType::Flag, "{text}");
        assert_eq!(m.value, ModValue::Bool(true), "{text}");
    }
}

/// `Armour applies to Fire, Cold and Lightning Damage taken from Hits instead of
/// Physical Damage` (ModParser.lua:2545-2550) -> three-element
/// `ArmourAppliesTo<X>DamageTaken` BASE 100 mods + the
/// `ArmourDoesNotApplyToPhysicalDamageTaken` flag. Consumed by taken.rs's
/// armour_applies_pct.
#[test]
fn parses_armour_applies_to_fcl_instead_of_physical() {
    let o = parse_mod(
        "Armour applies to Fire, Cold and Lightning Damage taken from Hits instead of Physical Damage",
    )
    .unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 4, "{:?}", o.mods);
    for (m, el) in o.mods.iter().zip(["Fire", "Cold", "Lightning"]) {
        assert_eq!(
            m.name,
            ModName::from(format!("ArmourAppliesTo{el}DamageTaken"))
        );
        assert_eq!(m.mod_type, ModType::Base);
        assert_eq!(m.value, ModValue::Number(100.0));
    }
    assert_eq!(
        o.mods[3].name,
        ModName::from("ArmourDoesNotApplyToPhysicalDamageTaken")
    );
    assert_eq!(o.mods[3].mod_type, ModType::Flag);
}

/// `N% of Armour applies to Fire, Cold and Lightning Damage taken from Hits`
/// (ModParser.lua:2551-2555) -> three-element BASE N mods (no "instead" flag).
#[test]
fn parses_pct_of_armour_applies_to_fcl() {
    let o = parse_mod("50% of Armour applies to Fire, Cold and Lightning Damage taken from Hits")
        .unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 3, "{:?}", o.mods);
    for (m, el) in o.mods.iter().zip(["Fire", "Cold", "Lightning"]) {
        assert_eq!(
            m.name,
            ModName::from(format!("ArmourAppliesTo{el}DamageTaken"))
        );
        assert_eq!(m.mod_type, ModType::Base);
        assert_eq!(m.value, ModValue::Number(50.0));
    }
}

/// `Armour applies to Elemental Damage` (ModParser.lua:2556-2560) and
/// `+N% of Armour also applies to Elemental Damage` (:2561-2565) -> three-element
/// BASE mods.
#[test]
fn parses_armour_applies_to_elemental_damage_variants() {
    for (text, expect) in [
        ("Armour applies to Elemental Damage", 100.0),
        ("+30% of Armour also applies to Elemental Damage", 30.0),
        ("25% of Armour applies to Elemental Damage", 25.0),
    ] {
        let o = parse_mod(text).unwrap();
        assert_eq!(o.status, ParseStatus::Parsed, "{text}");
        assert_eq!(o.mods.len(), 3, "{text}: {:?}", o.mods);
        for (m, el) in o.mods.iter().zip(["Fire", "Cold", "Lightning"]) {
            assert_eq!(
                m.name,
                ModName::from(format!("ArmourAppliesTo{el}DamageTaken")),
                "{text}"
            );
            assert_eq!(m.value, ModValue::Number(expect), "{text}");
        }
    }
}

/// `Energy Shield protects Mana instead of Life` (the Eldritch Battery family,
/// ModParser.lua:2465) -> `EnergyShieldProtectsMana` FLAG. Consumed by
/// keystone_registry.rs's DefenceKeystones -> pool_damage/ehp/defence.
#[test]
fn parses_energy_shield_protects_mana() {
    assert_flags(
        "Energy Shield protects Mana instead of Life",
        &["EnergyShieldProtectsMana"],
    );
}

/// `Converts all Evasion Rating to Armour` (the Iron Reflexes family,
/// ModParser.lua:2369) -> `IronReflexes` FLAG + `EvasionConvertToArmour` BASE 100.
/// Consumed by defence.rs's five-way ConvertTo matrix + keystone_registry
/// (interacts with Unbreakable).
#[test]
fn parses_converts_all_evasion_rating_to_armour() {
    let o = parse_mod("Converts all Evasion Rating to Armour").unwrap();
    assert_eq!(o.status, ParseStatus::Parsed);
    assert_eq!(o.mods.len(), 2, "{:?}", o.mods);
    assert_eq!(o.mods[0].name, ModName::from("IronReflexes"));
    assert_eq!(o.mods[0].mod_type, ModType::Flag);
    assert_eq!(o.mods[1].name, ModName::from("EvasionConvertToArmour"));
    assert_eq!(o.mods[1].mod_type, ModType::Base);
    assert_eq!(o.mods[1].value, ModValue::Number(100.0));
}

/// `Chance to Deflect is Lucky` (ModParser.lua:4202) -> `DeflectIsLucky` FLAG.
/// Consumed by defence_panels.rs's deflect-chance lucky-roll math.
#[test]
fn parses_chance_to_deflect_is_lucky() {
    assert_flags("Chance to Deflect is Lucky", &["DeflectIsLucky"]);
}

/// `Chance to Block Damage is Lucky` (ModParser.lua:4371) is a single flag;
/// `(Your )?Chance to Block is Lucky` (:4372) is the full set of four flags.
/// Consumed by defence_panels.rs's effective(BlockChance/SpellBlockChance);
/// the Projectile/SpellProjectile flags currently have no consumer (kept only
/// to match the vendor shape).
#[test]
fn parses_chance_to_block_is_lucky_variants() {
    assert_flags("Chance to Block Damage is Lucky", &["BlockChanceIsLucky"]);
    let all_four = [
        "BlockChanceIsLucky",
        "ProjectileBlockChanceIsLucky",
        "SpellBlockChanceIsLucky",
        "SpellProjectileBlockChanceIsLucky",
    ];
    assert_flags("Your Chance to Block is Lucky", &all_four);
    assert_flags("Chance to Block is Lucky", &all_four);
}

/// "Non-Channelling Spells …" names the type a skill must not have. The
/// restriction is on the skill, so the line is for every spell that is not
/// channelled and for no spell that is.
#[test]
fn a_non_channelling_line_is_for_skills_that_are_not_channelled() {
    let parsed =
        parse_mod("Non-Channelling Spells deal 6% increased Damage per 100 maximum Mana").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    assert_eq!(parsed.mods.len(), 1);
    let modifier = &parsed.mods[0];
    assert!(
        modifier
            .tags
            .contains(&ModTag::SkillTypesNeg(SkillTypes::CHANNEL)),
        "{modifier:?}"
    );

    let mut db = ModDb::new();
    db.add_list(parsed.mods);
    let names = [ModName::from("SpellDamage"), ModName::from("Damage")];
    let cast = CalcConfig::spell().with_multiplier("Mana", 1000.0);
    let channelled = cast.clone().with_skill_types(SkillTypes::CHANNEL);
    assert_eq!(db.sum(ModType::Inc, &cast, &names), 60.0);
    assert_eq!(db.sum(ModType::Inc, &channelled, &names), 0.0);

    // The other phrasings carry the same restriction.
    for line in [
        "Non-Channelling Skills have 3% increased Spell Critical Hit Chance per 100 maximum Mana",
        "20% increased effect of Non-Curse Auras from your Skills",
    ] {
        let parsed = parse_mod(line).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed, "{line}: {parsed:?}");
        assert!(
            parsed.mods.iter().all(|modifier| modifier
                .tags
                .iter()
                .any(|tag| matches!(tag, ModTag::SkillTypesNeg(_)))),
            "{line}: {parsed:?}"
        );
    }
}

/// "Bear Skills Convert 80% of Physical Damage to Fire Damage" (the game stat
/// `non_skill_physical_damage_%_to_convert_to_fire_with_bear_skills`) is a
/// conversion for the skills of the game type Bear, and for no other skill.
#[test]
fn a_bear_skills_conversion_is_for_bear_skills() {
    let parsed = parse_mod("Bear Skills Convert 80% of Physical Damage to Fire Damage").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    assert_eq!(parsed.mods.len(), 1);
    let bear = crate::support::test_skill_type_table()
        .from_name("Bear")
        .unwrap();
    let modifier = &parsed.mods[0];
    assert!(
        modifier.tags.contains(&ModTag::SkillTypes(bear.clone())),
        "{modifier:?}"
    );

    let mut db = ModDb::new();
    db.add_list(parsed.mods);
    let names = [ModName::from("PhysicalDamageConvertToFire")];
    let attack = CalcConfig::attack();
    let bear_attack = attack.clone().with_skill_types(SkillTypes::ATTACK | bear);
    assert_eq!(db.sum(ModType::Base, &bear_attack, &names), 80.0);
    assert_eq!(db.sum(ModType::Base, &attack, &names), 0.0);
}

/// "Damage with Warcries" is damage of warcries and "with Fire Skills" of
/// skills with the Fire type: a skill answers to the keywords of its types.
#[test]
fn skill_keywords_restrict_to_the_skills_of_those_types() {
    use pobr_data::skill::SkillTypes;
    let warcry = parse_mod("40% increased Damage with Warcries")
        .unwrap()
        .mods;
    let fire = parse_mod("20% increased Damage with Fire Skills")
        .unwrap()
        .mods;
    assert_eq!(warcry[0].keyword_flags, KeywordFlags::WARCRY);
    assert_eq!(fire[0].keyword_flags, KeywordFlags::FIRE);

    let table = crate::support::test_skill_type_table();
    let skill = |names: &[&str]| {
        let types = names
            .iter()
            .filter_map(|name| table.from_name(name))
            .fold(SkillTypes::NONE, |all, one| all | one);
        CalcConfig::new()
            .with_keyword_flags(pobr_rules::skill_env::skill_keyword_flags(types, &table))
    };
    let infernal_cry = skill(&["Warcry", "Fire", "Area"]);
    let detonate_dead = skill(&["Spell", "Fire", "Physical", "Area"]);
    let ice_shot = skill(&["Attack", "Cold", "Projectile"]);
    assert!(warcry[0].matches(&infernal_cry));
    assert!(!warcry[0].matches(&detonate_dead));
    assert!(fire[0].matches(&detonate_dead));
    assert!(!fire[0].matches(&ice_shot));
}

#[test]
fn coming_calamity_resistance_override_requires_presence() {
    let parsed = parse_mod("Enemies in your Presence have no Elemental Resistances").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    let mut enemy = ModDb::new();
    for outer in parsed.mods {
        assert_eq!(outer.name.as_str(), "EnemyModifier");
        let ModValue::NestedMods(inner) = outer.value else {
            panic!("expected enemy modifiers");
        };
        enemy.add_list(inner);
    }
    for present in [false, true] {
        let cfg = CalcConfig::attack().with_condition("EnemyInPresence", present);
        for stat in ["FireResist", "ColdResist", "LightningResist"] {
            assert_eq!(
                enemy.override_(&cfg, stat),
                present.then_some(0.0),
                "{stat}"
            );
        }
        assert_eq!(enemy.override_(&cfg, "ChaosResist"), None);
    }
}

#[test]
fn blood_price_and_radiant_grief_preserve_presence_semantics() {
    let parsed = parse_mod("Enemies in your Presence have at least 10% of Life Reserved").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "EnemyModifier", "{parsed:?}");
    assert!(
        parsed.mods[0]
            .tags
            .contains(&ModTag::condition("EnemyInPresence", false)),
        "{parsed:?}"
    );
    let doubled = parse_mod("Presence Radius is doubled").unwrap();
    assert_eq!(doubled.status, ParseStatus::Parsed);
    assert_eq!(doubled.mods[0].name.as_str(), "PresenceRadius");
}

#[test]
fn spell_mana_cost_efficiency_retains_its_spell_scope() {
    // base_spell_mana_cost_efficiency_+%: 39% applies only to Spell skills.
    let outcome = parse_mod("39% increased Mana Cost Efficiency of Spells").unwrap();
    assert_eq!(outcome.status, ParseStatus::Parsed);
    assert_eq!(outcome.mods.len(), 1);
    let modifier = &outcome.mods[0];
    assert_eq!(modifier.name, ModName::from("ManaCostEfficiency"));
    assert_eq!(modifier.mod_type, ModType::Inc);
    assert_eq!(modifier.value, ModValue::Number(39.0));
    assert!(modifier.matches(&pobr_calc::CalcConfig::spell()));
    assert!(!modifier.matches(&pobr_calc::CalcConfig::attack()));
    assert!(!modifier.matches(&pobr_calc::CalcConfig::new()));
}

#[test]
fn grants_onslaught_requires_an_active_utility_effect() {
    // charm_gain_onslaught_during_effect / gain_onslaught_during_flask_effect.
    for text in [
        "Grants Onslaught during effect",
        "Grants Onslaught during flask effect",
    ] {
        let outcome = parse_mod(text).unwrap();
        assert_eq!(outcome.status, ParseStatus::Parsed);
        assert_eq!(outcome.mods.len(), 2);
        let mut db = pobr_calc::ModDb::new();
        for modifier in outcome.mods {
            assert_eq!(modifier.name, ModName::from("Condition:Onslaught"));
            assert_eq!(modifier.mod_type, ModType::Flag);
            db.add_mod(modifier);
        }
        assert!(!db.flag(&pobr_calc::CalcConfig::new(), "Condition:Onslaught"));
        for condition in ["UsingCharm", "UsingFlask"] {
            assert!(db.flag(
                &pobr_calc::CalcConfig::new().with_condition(condition, true),
                "Condition:Onslaught"
            ));
        }
    }
}

#[test]
fn utility_triggers_are_recognized_no_effect() {
    // local_flask_use_on_*, local_charm_trigger_when_cursed,
    // local_%_chance_to_gain_flask_charge_on_kill and the mana-overflow stat.
    for text in [
        "Used when you kill a Rare or Unique enemy",
        "Used when you become Frozen",
        "Used when you become Ignited",
        "Used when you become Stunned",
        "Used when you are affected by a Slow",
        "Used when you start Bleeding",
        "Used when you become Cursed",
        "Used when you take Chaos damage from a Hit",
        "Used when Charges reach full",
        "Used when you Hit a Rare or Unique Enemy, if not already in effect",
    ] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed, "{text}: {parsed:?}");
        assert!(parsed.mods.is_empty(), "{text}: {parsed:?}");
        assert!(parsed.special_meta.unwrap().no_effect, "{text}");
    }
    // Unknown triggers stay visible instead of accepting any arbitrary suffix.
    assert_ne!(
        parse_mod("Used when you invent a mechanic").unwrap().status,
        ParseStatus::Parsed
    );
}

#[test]
fn charm_mana_on_use_is_an_amount_with_game_provenance() {
    // CharmGainManaOnUse8 rolls 230..300 of charm_recover_X_mana_when_used.
    let parsed = parse_mod("Recover 300 Mana when Used").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed);
    assert_eq!(parsed.mods.len(), 1);
    let modifier = &parsed.mods[0];
    assert_eq!(modifier.name.as_str(), "UtilityManaOnUse");
    assert_eq!(modifier.mod_type, ModType::Base);
    assert_eq!(modifier.value, ModValue::Number(300.0));
}

#[test]
fn flask_overflow_does_not_change_uncapped_per_use_recovery() {
    // local_unique_flask_mana_flask_recovery_can_overcap_mana_during_flask_effect.
    let parsed =
        parse_mod("Mana Recovery from Flasks can Overflow maximum Mana during Effect").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed);
    assert!(parsed.mods.is_empty());
    assert!(parsed.special_meta.unwrap().no_effect);
}

#[test]
fn kill_charge_chance_reports_chance_for_configured_kill_rate() {
    // FlaskChanceRechargeOnKill3: 31..35% chance; the engine turns kills/s x
    // chance into charges/s once enemyKillsPerSecond is configured, so the
    // rule stores the chance instead of staying unmodelled.
    let parsed = parse_mod("35% Chance to gain a Charge when you kill an enemy").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed);
    assert_eq!(parsed.mods.len(), 1);
    let modifier = &parsed.mods[0];
    assert_eq!(modifier.name.as_str(), "FlaskChargeOnKillChance");
    assert_eq!(modifier.mod_type, ModType::Base);
    assert_eq!(modifier.value, ModValue::Number(35.0));
}

#[test]
fn slowing_potency_uses_the_game_stat() {
    for (text, value) in [
        ("30% reduced Slowing Potency of Debuffs on You", -30.0),
        (
            "8% reduced [Slow|Slowing] Potency of [Debuff|Debuffs] on You",
            -8.0,
        ),
        ("10% increased Slowing Potency of Debuffs on You", 10.0),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
        assert_eq!(parsed.mods.len(), 1);
        let modifier = &parsed.mods[0];
        assert_eq!(modifier.name.as_str(), "SlowEffectOnSelf");
        assert_eq!(modifier.mod_type, ModType::Inc);
        assert_eq!(modifier.value, ModValue::Number(value));
    }
}

#[test]
fn armour_break_increases_scale_the_per_hit_break() {
    // Exposed Wounds gives 30% increased break against ailmented targets.
    let plain = parse_mod("Break 20% increased Armour").unwrap();
    assert_eq!(plain.mods.len(), 1, "{plain:?}");
    assert_eq!(plain.mods[0].name.as_str(), "ArmourBreakPerHit");
    assert_eq!(plain.mods[0].mod_type, ModType::Inc);
    assert_eq!(plain.mods[0].value, ModValue::Number(20.0));
    assert!(plain.mods[0].tags.is_empty());
    let ailments = parse_mod(
        "[Hit|Hits] [ArmourBreak|Break] 30% increased [Armour] on targets with [Ailments]",
    )
    .unwrap();
    assert_eq!(ailments.mods.len(), 1, "{ailments:?}");
    assert_eq!(ailments.mods[0].value, ModValue::Number(30.0));
    match &ailments.mods[0].tags[..] {
        [
            ModTag::ConditionAnyOf {
                vars,
                negated: false,
            },
        ] => {
            assert!(vars.iter().any(|var| var == "EnemyIgnited"), "{vars:?}");
            assert!(vars.iter().any(|var| var == "EnemyBleeding"), "{vars:?}");
        }
        tags => panic!("expected an enemy ailment condition, got {tags:?}"),
    }
}

/// Lines that feed the effect views (`calc::effect_views`): one modifier
/// each, with the game's numbers. Remnant Attraction 10%, Seeing Stars 25%
/// Daze duration, Maiming Strike 25% attack Maim, Exposed Wounds' Armour
/// Break increases, Hex Master's doubled curse delay, Thawing Charm's
/// recharge start and the Elemental Infusion limits.
#[test]
fn effect_view_lines_parse_to_their_modifiers() {
    for (text, name, mod_type, value) in [
        (
            "10% chance to create an additional [Remnant]",
            "AdditionalRemnantChance",
            ModType::Base,
            10.0,
        ),
        (
            "+17% chance to create an additional Remnant",
            "AdditionalRemnantChance",
            ModType::Base,
            17.0,
        ),
        (
            "25% increased Daze Duration",
            "DazeDuration",
            ModType::Inc,
            25.0,
        ),
        (
            "Attacks have 25% chance to Maim on Hit",
            "MaimChance",
            ModType::Base,
            25.0,
        ),
        (
            "10% chance to Blind Enemies on Hit with Attacks",
            "BlindChance",
            ModType::Base,
            10.0,
        ),
        (
            "50% increased Blind duration",
            "BlindDuration",
            ModType::Inc,
            50.0,
        ),
        (
            "Break 30% increased Armour",
            "ArmourBreakPerHit",
            ModType::Inc,
            30.0,
        ),
        (
            "Hits Break 50 Armour",
            "ArmourBreakPerHit",
            ModType::Base,
            50.0,
        ),
        (
            "Break Armour equal to 10% of Physical Damage dealt",
            "PhysicalDamageAsArmourBreak",
            ModType::Base,
            10.0,
        ),
        (
            "Double Activation Delay of Curses",
            "CurseDelay",
            ModType::More,
            100.0,
        ),
        (
            "Energy Shield Recharge starts on use",
            "EnergyShieldRechargeBase",
            ModType::Override,
            0.0,
        ),
        (
            "+1 to maximum Fire Infusions",
            "MaximumFireInfusions",
            ModType::Base,
            1.0,
        ),
        (
            "+1 to maximum number of Elemental Infusions",
            "MaximumElementalInfusions",
            ModType::Base,
            1.0,
        ),
        (
            "20% reduced Surrounded Area of Effect",
            "SurroundedArea",
            ModType::Inc,
            -20.0,
        ),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed, "{text}: {parsed:?}");
        assert_eq!(parsed.mods.len(), 1, "{text}: {parsed:?}");
        let modifier = &parsed.mods[0];
        assert_eq!(modifier.name.as_str(), name, "{text}");
        assert_eq!(modifier.mod_type, mod_type, "{text}");
        assert_eq!(modifier.value.as_number(), Some(value), "{text}");
    }
    let chaos = parse_mod("Immune to Chaos Damage").unwrap();
    assert_eq!(chaos.mods.len(), 1, "{chaos:?}");
    assert_eq!(chaos.mods[0].name.as_str(), "ChaosImmune");
}

#[test]
fn primed_pin_is_an_application_rule_without_granting_buildup() {
    let text = "Pin Enemies which are Primed for Pinning";
    let parsed = parse_mod(text).unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{text}: {parsed:?}");
    assert_eq!(parsed.mods.len(), 1, "{text}: {parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "PinOnPrimed");
    let meta = parsed.special_meta.unwrap();
    assert!(!meta.no_effect);
    assert_eq!(meta.entry_id, "pin_on_primed");
}

#[test]
fn pin_sources_opt_damage_types_into_pin_buildup() {
    // Bone Chains: the critical Physical portion of spell hits only.
    let parsed = parse_mod("Physical Spell Critical Hits build Pin").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    assert_eq!(parsed.mods.len(), 1, "{parsed:?}");
    let spell = &parsed.mods[0];
    assert_eq!(spell.name.as_str(), "PhysicalCanPin");
    assert!(spell.flags.intersects(ModFlags::SPELL));
    assert!(spell.tags.iter().any(|tag| matches!(
        tag,
        ModTag::Condition { var, negated: false, .. } if var == "CriticalStrike"
    )));
    // Bushwhack boots / Fenumus' Rune of Spinning: base_physical_damage_can_pin.
    let parsed = parse_mod("Physical Damage is Pinning").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    assert_eq!(parsed.mods.len(), 1, "{parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "PhysicalCanPin");
    assert!(parsed.mods[0].tags.is_empty());
    // Chainsting: local_all_damage_can_pin names the weapon's hand.
    let parsed =
        parse_mod("All Damage from Hits with this Weapon Contributes to Pin Buildup").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    assert_eq!(parsed.mods.len(), 1, "{parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "CanPin");
    assert!(parsed.mods[0].tags.iter().any(|tag| matches!(
        tag,
        ModTag::Condition { var, .. } if var == "{Hand}Attack"
    )));
    // Mercenary: projectile hits (extracted from the exporter's table).
    let parsed = parse_mod("Projectile Damage builds Pin").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed, "{parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "CanPin");
    assert!(parsed.mods[0].flags.intersects(ModFlags::PROJECTILE));
}

#[test]
fn chaos_inoculation_line_grants_bleed_immunity() {
    // keystone_chaos_inoculation: "Immune to Chaos Damage and Bleeding". The
    // chaos half comes from the keystone's "Maximum Life is 1" line.
    let parsed = parse_mod("Immune to Chaos Damage and Bleeding").unwrap();
    assert_eq!(parsed.status, ParseStatus::Parsed);
    assert_eq!(parsed.mods.len(), 1);
    assert_eq!(parsed.mods[0].name.as_str(), "BleedImmune");
}

#[test]
fn incoming_debuff_lines_produce_player_modifier_views() {
    for (text, name, value) in [
        (
            "30% reduced effect of Curses on you",
            "CurseEffectOnSelf",
            -30.0,
        ),
        (
            "30% increased effect of Curses on you",
            "CurseEffectOnSelf",
            30.0,
        ),
        (
            "50% reduced Duration of Bleeding on You",
            "SelfBleedDuration",
            -50.0,
        ),
        (
            "20% reduced Duration of Ailments on You",
            "SelfAilmentDuration",
            -20.0,
        ),
        (
            "20% reduced Poison Duration on you",
            "SelfPoisonDuration",
            -20.0,
        ),
        (
            "20% reduced Ignite Duration on you",
            "SelfIgniteDuration",
            -20.0,
        ),
        (
            "20% reduced Chill Duration on you",
            "SelfChillDuration",
            -20.0,
        ),
        (
            "20% reduced Freeze Duration on you",
            "SelfFreezeDuration",
            -20.0,
        ),
        (
            "20% reduced Shock Duration on you",
            "SelfShockDuration",
            -20.0,
        ),
        (
            "20% reduced Elemental Ailment Duration on you",
            "SelfElementalAilmentDuration",
            -20.0,
        ),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed, "{text}: {parsed:?}");
        assert_eq!(parsed.mods.len(), 1, "{text}: {parsed:?}");
        assert_eq!(parsed.mods[0].name.as_str(), name);
        assert_eq!(parsed.mods[0].mod_type, ModType::Inc);
        assert_eq!(parsed.mods[0].value, ModValue::Number(value));
    }
    for (text, name) in [
        (
            "Immune to [CorruptedBlood|Corrupted Blood]",
            "CorruptedBloodImmune",
        ),
        (
            "Corrupted Blood cannot be inflicted on you",
            "CorruptedBloodImmune",
        ),
        ("You cannot be Hindered", "HinderImmune"),
        ("Immune to [Maim]", "MaimImmune"),
        ("Immune to [Hinder]", "HinderImmune"),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.mods.len(), 1, "{text}: {parsed:?}");
        assert_eq!(parsed.mods[0].name.as_str(), name);
        assert_eq!(parsed.mods[0].mod_type, ModType::Flag);
        assert_eq!(parsed.mods[0].value, ModValue::Bool(true));
    }
}

#[test]
fn equipped_defence_and_recharge_text_keep_their_scope_and_reader_names() {
    for (text, names, condition) in [
        (
            "75% increased Energy Shield from Equipped Focus",
            vec!["EnergyShield"],
            "UsingFocus",
        ),
        (
            "100% increased Armour, Evasion and Energy Shield from Equipped Shield",
            vec!["Armour", "Evasion", "EnergyShield"],
            "UsingShield",
        ),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed);
        assert_eq!(parsed.mods.len(), names.len());
        for name in names {
            let modifier = parsed
                .mods
                .iter()
                .find(|m| m.name.as_str() == name)
                .unwrap();
            assert_eq!(modifier.slot_name(), Some("weapon2"));
            assert!(modifier.tags.contains(&ModTag::condition(condition, false)));
        }
    }
    for (text, name, value) in [
        (
            "20% increased Energy Shield Recharge Rate",
            "EnergyShieldRecharge",
            20.0,
        ),
        (
            "20% reduced Energy Shield Recharge Rate",
            "EnergyShieldRecharge",
            -20.0,
        ),
        (
            "12% faster start of Energy Shield Recharge",
            "EnergyShieldRechargeFaster",
            12.0,
        ),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed);
        assert_eq!(parsed.mods.len(), 1);
        assert_eq!(parsed.mods[0].name.as_str(), name);
        assert_eq!(parsed.mods[0].value.as_number(), Some(value));
    }
}

#[test]
fn focus_special_rule_precedes_the_generic_offhand_phrase() {
    use pobr_data::catalog::parser_rules::ModParserRulesDoc;
    use pobr_rules::parse::mod_parser::{CompiledParserRules, parse_mod_engine};

    // The extracted phrase scopes any off-hand. The curated game rule adds
    // the Focus requirement without changing the generic compiler or its data.
    let raw = std::fs::read_to_string(
        crate::support::test_data_dir().join("overlay/mod_parser_rules.json"),
    )
    .unwrap();
    let doc: ModParserRulesDoc = serde_json::from_str(&raw).unwrap();
    let generic_rules = CompiledParserRules::compile(&doc).unwrap();
    for (text, value) in [
        ("75% increased Energy Shield from Equipped Focus", 75.0),
        (
            "40% increased [EnergyShield|Energy Shield] from Equipped [Focus]",
            40.0,
        ),
    ] {
        let generic = parse_mod_engine(text, &generic_rules);
        assert_eq!(generic.status, ParseStatus::Parsed);
        assert!(generic.special_meta.is_none());
        assert_eq!(generic.mods.len(), 1);
        assert_eq!(generic.mods[0].slot_name(), Some("weapon2"));
        assert!(
            !generic.mods[0]
                .tags
                .contains(&ModTag::condition("UsingFocus", false))
        );

        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed);
        assert_eq!(
            parsed.special_meta.as_ref().unwrap().entry_id,
            "energy_shield_from_equipped_focus"
        );
        assert_eq!(parsed.mods.len(), 1);
        let modifier = &parsed.mods[0];
        assert_eq!(modifier.name.as_str(), "EnergyShield");
        assert_eq!(modifier.mod_type, ModType::Inc);
        assert_eq!(modifier.value.as_number(), Some(value));
        assert_eq!(modifier.slot_name(), Some("weapon2"));
        assert!(
            modifier
                .tags
                .contains(&ModTag::condition("UsingFocus", false))
        );
    }
}

#[test]
fn utility_followup_rules_preserve_game_amounts_and_distinguish_missing_models() {
    for (text, name, value) in [
        ("Recover 350 Life when Used", "UtilityLifeOnUse", 350.0),
        ("Also grants 500 Guard", "CharmGuard", 500.0),
    ] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed);
        assert_eq!(parsed.mods.len(), 1);
        let modifier = &parsed.mods[0];
        assert_eq!(modifier.name.as_str(), name);
        assert_eq!(modifier.mod_type, ModType::Base);
        assert_eq!(modifier.value, ModValue::Number(value));
    }
    let doubled = parse_mod("Your Totem Limit is doubled").unwrap();
    assert_eq!(doubled.status, ParseStatus::Parsed);
    assert_eq!(doubled.mods.len(), 1);
    assert_eq!(doubled.mods[0].name.as_str(), "ActiveTotemLimit");
    assert_eq!(doubled.mods[0].mod_type, ModType::More);
    assert_eq!(doubled.mods[0].value, ModValue::Number(100.0));
    for (text, no_effect) in [("Corrupting will always result in change", true)] {
        let parsed = parse_mod(text).unwrap();
        assert_eq!(parsed.status, ParseStatus::Parsed, "{text}");
        assert!(parsed.mods.is_empty(), "{text}");
        assert_eq!(parsed.special_meta.unwrap().no_effect, no_effect, "{text}");
    }
}

/// Synthetic next-version rows extend the same parser vocabulary as equipment.
#[test]
fn weapon_rows_add_wielding_conditions_without_inventing_type_bits() {
    use pobr_data::catalog::WeaponTypeTable;
    use pobr_data::catalog::parser_rules::{
        FlagPhraseDef, ModParserRulesDoc, PreFlagDef, RuleEffectsDef, StatMapValue, TagTemplate,
    };
    use pobr_rules::parse::mod_parser::{CompiledParserRules, parse_mod_engine};

    let mut doc: ModParserRulesDoc = serde_json::from_str(
        &std::fs::read_to_string(
            crate::support::test_data_dir().join("overlay/mod_parser_rules.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let mut weapons = WeaponTypeTable::default();
    weapons.0.push(
        serde_json::from_str(r#"{"id":"Rapier","flag":"Rapier","one_hand":true,"melee":true}"#)
            .unwrap(),
    );
    let rules = CompiledParserRules::compile_with_weapon_types(&doc, &[], &weapons).unwrap();
    let text = "37% increased Damage while wielding a Rapier";
    let parsed = parse_mod_engine(text, &rules);
    assert!(parsed.is_complete(), "{text}: {parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "Damage");
    let mut db = ModDb::new();
    db.add_list(parsed.mods);
    for equipped in [false, true] {
        let cfg = CalcConfig::default().with_condition("UsingRapier", equipped);
        assert_eq!(
            db.sum(ModType::Inc, &cfg, &[ModName::from("Damage")]),
            if equipped { 37.0 } else { 0.0 },
            "equipped={equipped}",
        );
    }
    for text in [
        "37% increased Damage with Rapiers",
        "37% increased Rapier Damage",
    ] {
        assert!(!parse_mod_engine(text, &rules).is_complete(), "{text}");
    }
    // A frozen rule naming an unknown bit must not broaden to every hit.
    doc.flag_phrases.push(FlagPhraseDef {
        phrase: "with rapiers".into(),
        effects: RuleEffectsDef {
            flags: vec!["Hit".into(), "Rapier".into()],
            ..Default::default()
        },
    });
    let rules = CompiledParserRules::compile_with_weapon_types(&doc, &[], &weapons).unwrap();
    let parsed = parse_mod_engine("37% increased Damage with Rapiers", &rules);
    assert_eq!(parsed.status, ParseStatus::Unsupported);
    assert!(parsed.mods.is_empty());
    // Rejection must not depend on the flag having a weapon-table row.
    let rules =
        CompiledParserRules::compile_with_weapon_types(&doc, &[], &WeaponTypeTable::default())
            .unwrap();
    let parsed = parse_mod_engine("37% increased Damage with Rapiers", &rules);
    assert_eq!(parsed.status, ParseStatus::Unsupported);
    assert!(parsed.mods.is_empty());

    doc.pre_flags.push(PreFlagDef {
        pattern: "^rapier attacks deal ".into(),
        literal: Some("rapier attacks deal ".into()),
        anchored: true,
        effects: RuleEffectsDef {
            tags: vec![TagTemplate {
                tag_type: "ModFlagOr".into(),
                fields: [(
                    "mod_flags".into(),
                    StatMapValue::List(vec![StatMapValue::Text("Rapier".into())]),
                )]
                .into(),
            }],
            ..Default::default()
        },
        ..Default::default()
    });
    let rules = CompiledParserRules::compile_with_weapon_types(&doc, &[], &weapons).unwrap();
    let parsed = parse_mod_engine("Rapier Attacks deal 37% increased Damage", &rules);
    assert_eq!(parsed.status, ParseStatus::Unsupported);
    assert!(parsed.mods.is_empty());

    // Existing type bits scope the new name to the correct hand.
    let parsed = parse_mod_engine("37% increased Damage with Swords", &rules);
    assert!(parsed.is_complete(), "{parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "SwordDamage");
    let mut db = ModDb::new();
    db.add_list(parsed.mods);
    for (bit, expected) in [(ModFlags::SWORD, 37.0), (ModFlags::AXE, 0.0)] {
        let cfg = CalcConfig::default().with_flags(bit | ModFlags::HIT);
        assert_eq!(
            db.sum(ModType::Inc, &cfg, &[ModName::from("SwordDamage")]),
            expected,
        );
    }
    let parsed = parse_mod_engine("37% increased Damage with Quarterstaves", &rules);
    assert!(parsed.is_complete(), "{parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "QuarterstaffDamage");
    for (text, name) in [
        ("37% increased Damage with Spears", "SpearDamage"),
        ("37% increased Damage with Crossbows", "CrossbowDamage"),
        ("37% increased Damage with Bows", "BowDamage"),
        ("37% increased Damage with Maces", "MaceDamage"),
        ("37% increased Damage with Staves", "QuarterstaffDamage"),
    ] {
        let parsed = parse_mod_engine(text, &rules);
        assert!(parsed.is_complete(), "{text}: {parsed:?}");
        assert_eq!(parsed.mods[0].name.as_str(), name);
        assert_eq!(parsed.mods[0].flags, ModFlags::NONE, "{text}");
    }
}

#[test]
fn weapon_aliases_do_not_capture_existing_non_weapon_scopes() {
    use pobr_data::catalog::WeaponTypeTable;
    use pobr_data::catalog::parser_rules::ModParserRulesDoc;
    use pobr_rules::parse::mod_parser::{CompiledParserRules, parse_mod_engine};

    let doc: ModParserRulesDoc = serde_json::from_str(
        &std::fs::read_to_string(
            crate::support::test_data_dir().join("overlay/mod_parser_rules.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let mut weapons = WeaponTypeTable::default();
    weapons.0.push(
        serde_json::from_str(
            r#"{"id":"Spell","label":"Area","flag":"Sword","one_hand":true,"melee":true}"#,
        )
        .unwrap(),
    );
    weapons.0.push(
        serde_json::from_str(
            r#"{"id":"EmptyAlias","label":"","flag":"Axe","one_hand":true,"melee":true}"#,
        )
        .unwrap(),
    );
    let rules = CompiledParserRules::compile_with_weapon_types(&doc, &[], &weapons).unwrap();
    for scope in ["Spell", "Area"] {
        let text = format!("37% increased {scope} Damage");
        let parsed = parse_mod_engine(&text, &rules);
        assert!(parsed.is_complete(), "{text}: {parsed:?}");
        assert_eq!(parsed.mods[0].name.as_str(), format!("{scope}Damage"));
        assert_eq!(parsed.mods[0].flags, ModFlags::NONE);
    }
    let parsed = parse_mod_engine("37% increased Damage", &rules);
    assert!(parsed.is_complete(), "{parsed:?}");
    assert_eq!(parsed.mods[0].name.as_str(), "Damage");
    assert_eq!(parsed.mods[0].flags, ModFlags::NONE);
}

#[test]
fn stat_threshold_phrases_compile_into_mod_tags() {
    let below =
        crate::support::parse_mod("10% increased Movement Speed while Dexterity is below 100")
            .unwrap();
    assert!(below.is_complete(), "{below:?}");
    assert_eq!(
        below.mods[0].tags,
        vec![pobr_calc::ModTag::StatThreshold {
            stat: "Dexterity".into(),
            threshold: 99.0,
            upper: true,
        }]
    );

    let reserved =
        crate::support::parse_mod("20% increased Spell Damage if you have reserved Life and Mana")
            .unwrap();
    assert!(reserved.is_complete(), "{reserved:?}");
    assert_eq!(
        reserved.mods[0].tags,
        vec![
            pobr_calc::ModTag::StatThreshold {
                stat: "LifeReserved".into(),
                threshold: 1.0,
                upper: false,
            },
            pobr_calc::ModTag::StatThreshold {
                stat: "ManaReserved".into(),
                threshold: 1.0,
                upper: false,
            },
        ]
    );
}

#[test]
fn inevitable_attack_critical_hits_parses_with_attack_flag() {
    let global = parse_mod("Inevitable Critical Hits").unwrap();
    assert_eq!(global.status, ParseStatus::Parsed);
    assert_eq!(global.mods.len(), 1);
    assert_eq!(global.mods[0].name, ModName::from("InevitableCriticalHits"));
    assert!(global.mods[0].flags.is_empty());

    let attack = parse_mod("Inevitable Attack Critical Hits").unwrap();
    assert_eq!(attack.status, ParseStatus::Parsed);
    assert_eq!(attack.mods.len(), 1);
    assert_eq!(attack.mods[0].name, ModName::from("InevitableCriticalHits"));
    assert_eq!(attack.mods[0].flags, ModFlags::ATTACK);
}

#[test]
fn one_zero_target_and_two_metres_fallbacks_preserve_existing_rules_and_sources() {
    use pobr_calc::{ModTag, ModValue};

    // Noun forms Target / Targets / Target's fall back to Enemy / Enemies / Enemy's
    // while keeping the original source string.
    let targets = parse_mod("25% increased Damage with Hits against Targets").unwrap();
    let enemies = parse_mod("25% increased Damage with Hits against Enemies").unwrap();
    assert_eq!(targets.status, ParseStatus::Parsed);
    assert_eq!(targets.mods.len(), enemies.mods.len());
    assert_eq!(targets.mods[0].name, enemies.mods[0].name);
    assert_eq!(targets.mods[0].value, enemies.mods[0].value);
    assert_eq!(
        targets.mods[0].source.as_deref(),
        Some("25% increased Damage with Hits against Targets")
    );

    let targets_crit = parse_mod("+20% to Critical Hit Chance against Targets").unwrap();
    let enemy_crit = parse_mod("+20% to Critical Hit Chance against Enemies").unwrap();
    assert_eq!(targets_crit.status, ParseStatus::Parsed);
    assert_eq!(targets_crit.mods[0].name, enemy_crit.mods[0].name);
    assert_eq!(
        targets_crit.mods[0].source.as_deref(),
        Some("+20% to Critical Hit Chance against Targets")
    );

    // NestedMods (e.g. EnemyModifier) also restore original source text recursively.
    let nested_src = "Targets in your Presence have at least 10% of Life Reserved";
    let nested = parse_mod(nested_src).unwrap();
    assert_eq!(nested.status, ParseStatus::Parsed, "{nested:?}");
    assert_eq!(nested.mods[0].name.as_str(), "EnemyModifier");
    assert_eq!(nested.mods[0].source.as_deref(), Some(nested_src));
    let ModValue::NestedMods(inner) = &nested.mods[0].value else {
        panic!("expected NestedMods payload: {nested:?}");
    };
    assert_eq!(inner[0].source.as_deref(), Some(nested_src));

    // Primary-pass lines using "target" (existing rules) keep their exact primary parse.
    let existing =
        parse_mod("Spell Hits Gain 30% of Damage as Extra Physical Damage per Curse on target")
            .unwrap();
    assert_eq!(existing.status, ParseStatus::Parsed);
    assert!(!existing.mods.is_empty());

    // Verb forms ("target 1 additional ...", "can target ...", "target up to ...") must NOT
    // be rewritten to "enemy".
    for verb_line in [
        "Skills target 1 additional Target",
        "Skill targets 1 additional Target",
        "Skills can target 2 additional Enemies",
        "Projectiles target up to 2 Enemies",
    ] {
        let out = parse_mod(verb_line).unwrap();
        assert_eq!(
            out.status,
            ParseStatus::Unsupported,
            "verb-form line should not rewrite 'target': {verb_line} -> {out:?}"
        );
    }

    // Non-enemy subjects ("Minions within 2 metres of you ...") must not be
    // rewritten into enemy Condition:AtCloseRange.
    let minion_within_2m =
        parse_mod("Minions within 2 metres of you deal 20% increased Damage").unwrap();
    assert!(
        !minion_within_2m.mods.iter().any(|m| {
            let matches_close = |tag: &ModTag| {
                matches!(tag, ModTag::Condition { var, .. } if var == "AtCloseRange")
            };
            m.tags.iter().any(matches_close)
                || matches!(
                    &m.value,
                    ModValue::NestedMods(inner) if inner.iter().any(|n| n.tags.iter().any(matches_close))
                )
        }),
        "minion proximity must not become AtCloseRange: {minion_within_2m:?}"
    );

    // Preserving literal `pierced targets` phrases allows combined 1.0 fallbacks
    // (`within 2 metres of you` -> AtCloseRange) to keep matching.
    let pierced_close =
        parse_mod("25% increased Damage against pierced targets within 2 metres of you").unwrap();
    assert_eq!(
        pierced_close.status,
        ParseStatus::Parsed,
        "{pierced_close:?}"
    );
    assert!(
        pierced_close.mods.iter().any(|m| m
            .tags
            .iter()
            .any(|t| matches!(t, ModTag::Condition { var, .. } if var == "AtCloseRange"))),
        "{pierced_close:?}"
    );

    // "within 2 metres" / "within 2m" -> AtCloseRange, while "per enemy/target within 2 metres" -> per enemy in close range.
    for close_line in [
        "25% increased Attack Damage within 2 metres",
        "25% increased Attack Damage within 2m",
        "25% increased Attack Damage within 2 metres of you",
        "25% increased Attack Damage against Enemies within 2 metres of you",
        "25% increased Attack Damage against Targets within 2 metres of you",
    ] {
        let out = parse_mod(close_line).unwrap();
        assert_eq!(out.status, ParseStatus::Parsed, "{close_line}: {out:?}");
        assert!(
            out.mods.iter().any(|m| {
                m.tags.iter().any(|t| {
                    matches!(
                        t,
                        ModTag::Condition {
                            var,
                            negated: false,
                            ..
                        } if var == "AtCloseRange"
                    )
                })
            }),
            "{close_line}: {out:?}"
        );
        assert_eq!(out.mods[0].source.as_deref(), Some(close_line));
    }

    let direct_per = parse_mod("10% increased Attack Damage per enemy in close range").unwrap();
    assert_eq!(direct_per.status, ParseStatus::Parsed);
    for per_line in [
        "10% increased Attack Damage per enemy within 2 metres",
        "10% increased Attack Damage per target within 2m of you",
    ] {
        let out = parse_mod(per_line).unwrap();
        assert_eq!(out.status, ParseStatus::Parsed, "{per_line}: {out:?}");
        assert_eq!(out.mods.len(), direct_per.mods.len(), "{per_line}");
        assert_eq!(out.mods[0].name, direct_per.mods[0].name, "{per_line}");
        assert_eq!(out.mods[0].tags, direct_per.mods[0].tags, "{per_line}");
        assert_eq!(out.mods[0].source.as_deref(), Some(per_line));
    }

    // Distance-gated rules ("against enemies within N metres", Mauling Stuns) stay on primary
    // MultiplierThreshold when rewritten by Target->Enemy BEFORE Close Range fallback!
    for distance_gated in [
        "25% increased Attack Damage against Targets within 2 metres",
        "40% increased Stun Buildup against enemies within 2 metres",
        "40% increased Stun Buildup against Targets within 2 metres",
    ] {
        let out = parse_mod(distance_gated).unwrap();
        assert_eq!(out.status, ParseStatus::Parsed, "{distance_gated}: {out:?}");
        assert!(
            out.mods.iter().any(|m| {
                m.tags
                    .iter()
                    .any(|t| matches!(t, ModTag::MultiplierThreshold { var, .. } if var == "enemyDistance"))
            }),
            "expected MultiplierThreshold on {distance_gated}: {out:?}"
        );
        assert_eq!(out.mods[0].source.as_deref(), Some(distance_gated));
    }
}

#[test]
fn grants_and_removes_emit_hand_attack_placeholder() {
    use pobr_data::item::EquipmentSlot;
    use pobr_rules::ingest::item::apply_weapon_hand_conditions;

    for (text, expected_value) in [("Grants 5 Accuracy", 5.0), ("Removes 5 Accuracy", -5.0)] {
        let parsed = parse_mod(text).unwrap();
        assert!(parsed.is_complete(), "{text}: {parsed:?}");
        assert_eq!(parsed.mods.len(), 1);
        assert_eq!(parsed.mods[0].name.as_str(), "Accuracy");
        assert_eq!(parsed.mods[0].mod_type, ModType::Base);
        assert_eq!(parsed.mods[0].value, ModValue::Number(expected_value));
        assert!(
            parsed.mods[0]
                .tags
                .contains(&ModTag::condition("{Hand}Attack", false)),
            "{text}: expected {{Hand}}Attack placeholder, got {:?}",
            parsed.mods[0].tags
        );

        for (slot, matching, other) in [
            (EquipmentSlot::Weapon1, "MainHandAttack", "OffHandAttack"),
            (EquipmentSlot::Weapon2, "OffHandAttack", "MainHandAttack"),
        ] {
            let mut mods = parsed.mods.clone();
            apply_weapon_hand_conditions(&mut mods, slot);
            assert!(
                mods[0].matches(&CalcConfig::attack().with_condition(matching, true)),
                "{text}: {slot:?} should match {matching}"
            );
            assert!(
                !mods[0].matches(&CalcConfig::attack().with_condition(other, true)),
                "{text}: {slot:?} should not match {other}"
            );
        }
    }
}

#[test]
fn have_pierced_fallback_parses_completely_and_preserves_source() {
    let contracted =
        "Projectiles deal 50% increased Damage with Hits for each time they've pierced";
    let uncontracted =
        "Projectiles deal 50% increased Damage with Hits for each time they have Pierced";
    let direct = parse_mod(contracted).unwrap();
    let out = parse_mod(uncontracted).unwrap();
    assert!(out.is_complete(), "{out:?}");
    assert_eq!(out.mods.len(), direct.mods.len());
    assert_eq!(out.mods[0].name, direct.mods[0].name);
    assert_eq!(out.mods[0].mod_type, direct.mods[0].mod_type);
    assert_eq!(out.mods[0].value, direct.mods[0].value);
    assert_eq!(out.mods[0].flags, direct.mods[0].flags);
    assert_eq!(out.mods[0].tags, direct.mods[0].tags);
    assert_eq!(out.mods[0].source.as_deref(), Some(uncontracted));
}

#[test]
fn attacks_added_elemental_or_chaos_damage_from_max_life() {
    for (line, min_name, max_name) in [
        (
            "Attacks have added Fire damage equal to 3% of maximum Life",
            "FireDamageMin",
            "FireDamageMax",
        ),
        (
            "Attacks have added Cold damage equal to 4.5% of maximum Life",
            "ColdDamageMin",
            "ColdDamageMax",
        ),
        (
            "Attacks have added Lightning damage equal to 2% of maximum Life",
            "LightningDamageMin",
            "LightningDamageMax",
        ),
        (
            "Attacks have added Chaos damage equal to 3% of maximum Life",
            "ChaosDamageMin",
            "ChaosDamageMax",
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods.len(), 2, "{line}");
        assert_eq!(out.mods[0].name.as_str(), min_name);
        assert_eq!(out.mods[1].name.as_str(), max_name);
        for m in &out.mods {
            assert_eq!(m.mod_type, ModType::Base);
            assert_eq!(m.value, ModValue::Number(1.0));
            assert_eq!(m.flags, ModFlags::ATTACK);
            assert_eq!(m.source.as_deref(), Some(line));
            assert!(m.tags.iter().any(|t| matches!(
                t,
                ModTag::PercentStat { stat, percent: Some(_) } if stat == "Life"
            )));
        }
    }
}

#[test]
fn elemental_spell_and_minion_ailment_magnitude_rules() {
    for line in [
        "20% increased Magnitude of Elemental Ailments you inflict",
        "20% increased Magnitude of Elemental Ailments",
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods.len(), 3, "{line}");
        assert_eq!(out.mods[0].name.as_str(), "AilmentMagnitude");
        assert_eq!(out.mods[0].keyword_flags, KeywordFlags::IGNITE);
        assert_eq!(out.mods[1].name.as_str(), "EnemyChillMagnitude");
        assert_eq!(out.mods[2].name.as_str(), "EnemyShockMagnitude");
        assert!(out.mods.iter().all(|m| {
            m.mod_type == ModType::Inc
                && m.value == ModValue::Number(20.0)
                && m.flags == ModFlags::NONE
                && m.source.as_deref() == Some(line)
        }));
    }

    let spell_line = "20% increased Magnitude of Elemental Ailments you inflict with Spells";
    let spell = parse_mod(spell_line).unwrap();
    assert!(spell.is_complete(), "{spell:?}");
    assert_eq!(spell.mods.len(), 3);
    assert_eq!(spell.mods[0].name.as_str(), "AilmentMagnitude");
    assert_eq!(spell.mods[0].flags, ModFlags::SPELL);
    assert_eq!(spell.mods[0].keyword_flags, KeywordFlags::IGNITE);
    assert_eq!(spell.mods[0].source.as_deref(), Some(spell_line));

    let spell_ignite = CalcConfig::spell()
        .with_keyword_flags(KeywordFlags::IGNITE | KeywordFlags::AILMENT | KeywordFlags::FIRE_DOT);
    let attack_ignite = CalcConfig::attack()
        .with_keyword_flags(KeywordFlags::IGNITE | KeywordFlags::AILMENT | KeywordFlags::FIRE_DOT);
    let spell_bleed = CalcConfig::spell().with_keyword_flags(
        KeywordFlags::BLEED | KeywordFlags::AILMENT | KeywordFlags::PHYSICAL_DOT,
    );
    assert!(spell.mods[0].matches(&spell_ignite));
    assert!(!spell.mods[0].matches(&attack_ignite));
    assert!(!spell.mods[0].matches(&spell_bleed));
    assert!(spell.mods[1].matches(&CalcConfig::spell()));
    assert!(!spell.mods[1].matches(&CalcConfig::attack()));

    let minion_line = "Minions have 20% increased Magnitude of Damaging Ailments they inflict";
    let minion = parse_mod(minion_line).unwrap();
    assert!(minion.is_complete(), "{minion:?}");
    assert_eq!(minion.mods.len(), 1);
    assert_eq!(minion.mods[0].name.as_str(), "MinionModifier");
    assert_eq!(minion.mods[0].mod_type, ModType::List);
    assert_eq!(minion.mods[0].source.as_deref(), Some(minion_line));
    let nested = minion.mods[0].value.as_nested_mods().unwrap();
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].name.as_str(), "AilmentMagnitude");
    assert_eq!(nested[0].mod_type, ModType::Inc);
    assert_eq!(nested[0].value, ModValue::Number(20.0));
    assert_eq!(
        nested[0].keyword_flags,
        KeywordFlags::POISON | KeywordFlags::BLEED | KeywordFlags::IGNITE
    );
}

#[test]
fn every_rage_added_melee_attack_damage_rules() {
    for (elem, min_name, max_name) in [
        ("Physical", "PhysicalDamageMin", "PhysicalDamageMax"),
        ("Fire", "FireDamageMin", "FireDamageMax"),
        ("Cold", "ColdDamageMin", "ColdDamageMax"),
        ("Lightning", "LightningDamageMin", "LightningDamageMax"),
        ("Chaos", "ChaosDamageMin", "ChaosDamageMax"),
    ] {
        let line = format!("Every Rage also grants 2 to 3 Added {elem} Damage to Melee Attacks");
        let out = parse_mod(&line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods.len(), 2, "{line}");
        assert_eq!(out.mods[0].name.as_str(), min_name);
        assert_eq!(out.mods[0].value, ModValue::Number(2.0));
        assert_eq!(out.mods[1].name.as_str(), max_name);
        assert_eq!(out.mods[1].value, ModValue::Number(3.0));
        let melee_cfg = CalcConfig::attack()
            .with_flags(ModFlags::ATTACK | ModFlags::MELEE)
            .with_multiplier("RageEffect", 5.0);
        let bow_cfg = CalcConfig::attack().with_multiplier("RageEffect", 5.0);
        for (idx, expected) in [(0, 10.0), (1, 15.0)] {
            let m = &out.mods[idx];
            assert_eq!(m.mod_type, ModType::Base);
            assert_eq!(m.flags, ModFlags::ATTACK | ModFlags::MELEE);
            assert_eq!(m.source.as_deref(), Some(line.as_str()));
            assert!(
                m.tags
                    .iter()
                    .any(|t| matches!(t, ModTag::Multiplier { var, .. } if var == "RageEffect"))
            );
            assert!(m.matches(&melee_cfg));
            assert!(!m.matches(&bow_cfg));
            assert_eq!(m.effective_number(&melee_cfg), Some(expected));
        }
    }
}

#[test]
fn hits_with_weapon_penetrate_resistance_against_ailment_enemies_rules() {
    use pobr_data::item::EquipmentSlot;
    use pobr_rules::ingest::item::apply_weapon_hand_conditions;

    for (line, mod_name, enemy_cond) in [
        (
            "Hits with this Weapon Penetrate 50% Cold Resistance against Frozen Enemies",
            "ColdPenetration",
            "EnemyFrozen",
        ),
        (
            "Hits with this Weapon Penetrate 35% Cold Resistance against Chilled Enemies",
            "ColdPenetration",
            "EnemyChilled",
        ),
        (
            "Hits with this Weapon Penetrate 40% Fire Resistance against Ignited Enemies",
            "FirePenetration",
            "EnemyIgnited",
        ),
        (
            "Hits with this Weapon Penetrate 30% Lightning Resistance against Shocked Enemies",
            "LightningPenetration",
            "EnemyShocked",
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods.len(), 1);
        let m = &out.mods[0];
        assert_eq!(m.name.as_str(), mod_name);
        assert_eq!(m.mod_type, ModType::Base);
        assert_eq!(m.flags, ModFlags::HIT);
        assert_eq!(m.source.as_deref(), Some(line));
        assert!(m.tags.contains(&ModTag::condition("{Hand}Attack", false)));
        assert!(m.tags.contains(&ModTag::condition(enemy_cond, false)));
        assert!(
            m.tags.contains(&ModTag::SkillTypesNeg(
                crate::support::test_skill_type_table()
                    .from_name("NonWeaponAttack")
                    .unwrap()
            )),
            "{line}: missing negated NonWeaponAttack tag: {:?}",
            m.tags
        );

        let mut mods = out.mods.clone();
        apply_weapon_hand_conditions(&mut mods, EquipmentSlot::Weapon1);
        let hit_cfg = CalcConfig::attack().with_flags(ModFlags::ATTACK | ModFlags::HIT);
        assert!(
            mods[0].matches(
                &hit_cfg
                    .clone()
                    .with_condition("MainHandAttack", true)
                    .with_condition(enemy_cond, true)
            )
        );
        let non_weapon_cfg = hit_cfg
            .clone()
            .with_skill_types(
                crate::support::test_skill_type_table()
                    .from_name("NonWeaponAttack")
                    .unwrap(),
            )
            .with_condition("MainHandAttack", true)
            .with_condition(enemy_cond, true);
        assert!(!mods[0].matches(&non_weapon_cfg), "{line}");
        assert!(
            !mods[0].matches(
                &hit_cfg
                    .clone()
                    .with_condition("OffHandAttack", true)
                    .with_condition(enemy_cond, true)
            )
        );
        assert!(!mods[0].matches(&hit_cfg.with_condition("MainHandAttack", true)));
    }
}

#[test]
fn explode_mod_rules_emit_top_level_enemy_explode_chance_with_gating() {
    let cursed = parse_mod(
        "Cursed Enemies killed by you, or by Allies in your Presence, have a 33% chance to explode, dealing a quarter of their maximum Life as Chaos damage",
    )
    .unwrap();
    assert!(cursed.is_complete(), "{cursed:?}");
    let cursed_chance = cursed
        .mods
        .iter()
        .find(|m| m.name.as_str() == "EnemyExplodeChance")
        .expect("top-level EnemyExplodeChance");
    assert_eq!(cursed_chance.mod_type, ModType::Base);
    assert_eq!(cursed_chance.value, ModValue::Number(33.0));
    assert!(
        cursed_chance
            .tags
            .contains(&ModTag::condition("EnemyCursed", false))
    );
    assert!(
        !cursed.mods.iter().any(|m| m.name.as_str() == "ExplodeMod"),
        "legacy ExplodeMod wrapper must be flattened: {:?}",
        cursed.mods
    );

    let empowered = parse_mod(
        "Enemies you kill with Empowered Attacks have a 10% chance to Explode, dealing a tenth of their maximum Life as Fire Damage",
    )
    .unwrap();
    assert!(empowered.is_complete(), "{empowered:?}");
    let emp_chance = empowered
        .mods
        .iter()
        .find(|m| m.name.as_str() == "EnemyExplodeChance")
        .expect("top-level EnemyExplodeChance");
    assert_eq!(emp_chance.mod_type, ModType::Base);
    assert_eq!(emp_chance.value, ModValue::Number(10.0));
    assert_eq!(emp_chance.flags, ModFlags::ATTACK);
    assert!(
        emp_chance
            .tags
            .contains(&ModTag::condition("Empowered", false))
    );
    assert!(
        emp_chance.matches(
            &CalcConfig::attack()
                .with_flags(ModFlags::ATTACK)
                .with_condition("Empowered", true)
        )
    );
    assert!(!emp_chance.matches(&CalcConfig::attack().with_flags(ModFlags::ATTACK)));
    assert!(
        !emp_chance.matches(
            &CalcConfig::new()
                .with_flags(ModFlags::SPELL)
                .with_condition("Empowered", true)
        )
    );
}

#[test]
fn parses_1_0_preview_curated_rules_without_unparsed_text() {
    let rage = parse_mod("Every Rage also grants 1 Life gained per enemy killed").unwrap();
    assert!(rage.is_complete());
    assert_eq!(rage.mods.len(), 1);
    assert_eq!(rage.mods[0].name.as_str(), "LifeOnKill");
    assert_eq!(rage.mods[0].mod_type, ModType::Base);
    assert_eq!(rage.mods[0].value, ModValue::Number(1.0));
    assert_eq!(
        rage.mods[0].tags,
        vec![ModTag::multiplier("RageEffect", 1.0, None)]
    );

    for (line, mod_name) in [
        (
            "Life Leech recovers based on your Cold damage as well as Physical damage",
            "LifeLeechBasedOnColdDamage",
        ),
        (
            "Life Leech recovers based on your Fire damage as well as Physical damage",
            "LifeLeechBasedOnFireDamage",
        ),
        (
            "Life Leech recovers based on your Chaos damage as well as Physical damage",
            "LifeLeechBasedOnChaosDamage",
        ),
        (
            "You cannot increase the Rarity of Items found",
            "CannotIncreaseLootRarity",
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods.len(), 1, "{line}");
        assert_eq!(out.mods[0].name.as_str(), mod_name);
        assert_eq!(out.mods[0].mod_type, ModType::Flag);
        assert_eq!(out.mods[0].value, ModValue::Bool(true));
    }

    for (line, expected) in [
        (
            "10% of Fire Damage prevented Recouped as Life",
            vec![("FireDamagePreventedLifeRecoup", 10.0)],
        ),
        (
            "12% of Cold Damage prevented Recouped as Life",
            vec![("ColdDamagePreventedLifeRecoup", 12.0)],
        ),
        (
            "15% of Lightning Damage prevented Recouped as Life",
            vec![("LightningDamagePreventedLifeRecoup", 15.0)],
        ),
        (
            "8% of Elemental Damage prevented Recouped as Life",
            vec![
                ("FireDamagePreventedLifeRecoup", 8.0),
                ("ColdDamagePreventedLifeRecoup", 8.0),
                ("LightningDamagePreventedLifeRecoup", 8.0),
            ],
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        let actual: Vec<(&str, f64)> = out
            .mods
            .iter()
            .map(|m| (m.name.as_str(), m.value.as_number().unwrap()))
            .collect();
        assert_eq!(actual, expected, "{line}");
    }

    for (line, mod_name) in [
        ("You have no Lightning Resistance", "LightningResist"),
        ("You have no Fire Resistance", "FireResist"),
        ("You have no Cold Resistance", "ColdResist"),
        ("You have no Chaos Resistance", "ChaosResist"),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods.len(), 1, "{line}");
        assert_eq!(out.mods[0].name.as_str(), mod_name);
        assert_eq!(out.mods[0].mod_type, ModType::Override);
        assert_eq!(out.mods[0].value, ModValue::Number(0.0));
    }
}

#[test]
fn season_1_0_wording_fallbacks_and_rules_parse_cleanly() {
    for (line, expected_cond) in [
        (
            "10% increased Armour if you've consumed an Endurance Charge in the past 8 seconds",
            Some("ConsumedEnduranceChargePast8Seconds"),
        ),
        (
            "15% increased Damage if you've consumed a Frenzy Charge in the past 8 seconds",
            Some("ConsumedFrenzyChargePast8Seconds"),
        ),
        (
            "20% increased Critical Damage Bonus if you've consumed a Power Charge in the past 8 seconds",
            Some("ConsumedPowerChargePast8Seconds"),
        ),
        (
            "40% increased Life Regeneration rate if you have used a Life Flask in the past 8 seconds",
            Some("UsedLifeFlaskPast8Seconds"),
        ),
        (
            "50% of Skill Mana costs Converted to Life Costs if you've used a Life Flask in the past 8 seconds",
            Some("UsedLifeFlaskPast8Seconds"),
        ),
        (
            "30% increased Spell Damage if you've used a Mana Flask in the past 8 seconds",
            Some("UsedManaFlaskPast8Seconds"),
        ),
        (
            "10% increased Attack Speed if you've used a Flask in the past 8 seconds",
            Some("UsedFlaskPast8Seconds"),
        ),
        ("10% reduced Movement Speed Penalty while Blocking", None),
        (
            "35% increased Damage if you've dealt a Critical Hit in the past 8 seconds",
            None,
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert!(!out.mods.is_empty(), "{line}");
        if let Some(cond) = expected_cond {
            assert!(
                out.mods[0].tags.contains(&ModTag::condition(cond, false)),
                "{line}: missing {cond} in {:?}",
                out.mods[0].tags
            );
        }
    }

    for (line, expected_name, expected_percent) in [
        (
            "Add 12% of maximum Energy Shield to your Stun Threshold",
            "StunThreshold",
            12.0,
        ),
        (
            "Add 12% of maximum Energy Shield to your Ailment Threshold",
            "AilmentThreshold",
            12.0,
        ),
        (
            "Add 15% of maximum Energy Shield to your Freeze Threshold",
            "FreezeThreshold",
            15.0,
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods.len(), 1, "{line}");
        assert_eq!(out.mods[0].name.as_str(), expected_name);
        assert_eq!(out.mods[0].mod_type, ModType::Base);
        assert_eq!(out.mods[0].value, ModValue::Number(1.0));
        assert!(matches!(
            out.mods[0].tags.as_slice(),
            [ModTag::PercentStat { stat, percent: Some(p) }]
                if stat == "EnergyShield" && (*p - expected_percent).abs() < 1e-9
        ));
    }

    let proj = parse_mod("Bow Attacks have +1% Surpassing chance to fire an additional Projectile")
        .unwrap();
    assert!(proj.is_complete());
    assert_eq!(proj.mods[0].name.as_str(), "SurpassingProjectileChance");
    assert_eq!(proj.mods[0].mod_type, ModType::Base);
    assert_eq!(proj.mods[0].value, ModValue::Number(1.0));
    assert_eq!(proj.mods[0].flags, ModFlags::ATTACK | ModFlags::BOW);

    let pierce = parse_mod("+15% Surpassing chance to Pierce a target").unwrap();
    assert!(pierce.is_complete());
    assert_eq!(pierce.mods[0].name.as_str(), "PierceChance");
    assert_eq!(pierce.mods[0].mod_type, ModType::Base);
    assert_eq!(pierce.mods[0].value, ModValue::Number(15.0));
    assert_eq!(pierce.mods[0].flags, ModFlags::PROJECTILE);

    let open_dmg = parse_mod("Opening Blows deal 24% increased Damage").unwrap();
    assert!(open_dmg.is_complete());
    assert_eq!(open_dmg.mods[0].name.as_str(), "Damage");
    assert_eq!(open_dmg.mods[0].mod_type, ModType::Inc);
    assert_eq!(open_dmg.mods[0].flags, ModFlags::HIT);
    assert_eq!(
        open_dmg.mods[0].tags,
        vec![ModTag::condition("EnemyFullLife", false)]
    );

    let open_crit = parse_mod("Opening Blows have 30% increased Critical Damage Bonus").unwrap();
    assert!(open_crit.is_complete());
    assert_eq!(open_crit.mods[0].name.as_str(), "CriticalStrikeMultiplier");
    assert_eq!(open_crit.mods[0].mod_type, ModType::Inc);
    assert_eq!(
        open_crit.mods[0].tags,
        vec![ModTag::condition("EnemyFullLife", false)]
    );

    let minion = crate::support::test_skill_type_table()
        .from_name("Minion")
        .unwrap();
    let res_inc = parse_mod("10% increased Reservation Efficiency of non-Minion Skills").unwrap();
    assert!(res_inc.is_complete());
    assert_eq!(res_inc.mods[0].name.as_str(), "ReservationEfficiency");
    assert_eq!(res_inc.mods[0].mod_type, ModType::Inc);
    assert_eq!(res_inc.mods[0].value, ModValue::Number(10.0));
    assert_eq!(
        res_inc.mods[0].tags,
        vec![ModTag::SkillTypesNeg(minion.clone())]
    );

    let res_less = parse_mod("Non-Minion Skills have 50% less Reservation Efficiency").unwrap();
    assert!(res_less.is_complete());
    assert_eq!(res_less.mods[0].name.as_str(), "ReservationEfficiency");
    assert_eq!(res_less.mods[0].mod_type, ModType::More);
    assert_eq!(res_less.mods[0].value, ModValue::Number(-50.0));
    assert_eq!(res_less.mods[0].tags, vec![ModTag::SkillTypesNeg(minion)]);

    let used_by_totem = crate::support::test_skill_type_table()
        .from_name("UsedByTotem")
        .unwrap();
    for (line, mod_name, expected_val) in [
        (
            "10% increased Mana Cost Efficiency of Skills used by Totems",
            "ManaCostEfficiency",
            10.0,
        ),
        (
            "50% increased Cost Efficiency of Skills used by Totems",
            "CostEfficiency",
            50.0,
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}");
        assert_eq!(out.mods[0].name.as_str(), mod_name);
        assert_eq!(out.mods[0].mod_type, ModType::Inc);
        assert_eq!(out.mods[0].value, ModValue::Number(expected_val));
        assert_eq!(out.mods[0].keyword_flags, KeywordFlags::NONE);
        assert_eq!(
            out.mods[0].tags,
            vec![ModTag::SkillTypes(used_by_totem.clone())]
        );
    }

    let indomitable = parse_mod(
        "Modifiers which add a percentage of maximum Energy Shield to your Stun or Ailment Threshold add a percentage of maximum Mana to your Stun or Ailment Threshold instead",
    )
    .unwrap();
    assert!(indomitable.is_complete());
    assert_eq!(indomitable.mods.len(), 1);
    assert_eq!(
        indomitable.mods[0].name.as_str(),
        "StunAndAilmentThresholdESAddedUsesMana"
    );
    assert_eq!(indomitable.mods[0].mod_type, ModType::Flag);
    assert_eq!(indomitable.mods[0].value, ModValue::Bool(true));

    let req = parse_mod("Martial Weapons have 30% reduced Attribute Requirements").unwrap();
    assert!(req.is_complete());
    assert_eq!(
        req.mods[0].name.as_str(),
        "GlobalWeaponAttributeRequirements"
    );
    assert_eq!(req.mods[0].mod_type, ModType::Inc);
    assert_eq!(req.mods[0].value, ModValue::Number(-30.0));

    let life_phys =
        parse_mod("Attacks gain added Physical damage equal to 15% of their Life Cost").unwrap();
    assert!(life_phys.is_complete());
    assert_eq!(life_phys.mods.len(), 2);
    for (idx, mod_name) in ["PhysicalDamageMin", "PhysicalDamageMax"]
        .iter()
        .enumerate()
    {
        assert_eq!(life_phys.mods[idx].name.as_str(), *mod_name);
        assert_eq!(life_phys.mods[idx].mod_type, ModType::Base);
        assert_eq!(life_phys.mods[idx].flags, ModFlags::ATTACK);
        assert!(matches!(
            life_phys.mods[idx].tags.as_slice(),
            [ModTag::PercentStat { stat, percent: Some(p) }]
                if stat == "LifeCost" && (*p - 15.0).abs() < 1e-9
        ));
    }

    let cold_ignite =
        parse_mod("Cold Damage from Hits also Contributes to Flammability and Ignite Magnitudes")
            .unwrap();
    assert!(cold_ignite.is_complete());
    assert_eq!(cold_ignite.mods[0].name.as_str(), "ColdCanIgnite");
    assert_eq!(cold_ignite.mods[0].mod_type, ModType::Flag);
    assert_eq!(cold_ignite.mods[0].value, ModValue::Bool(true));

    let spell_martial =
        parse_mod("15% increased Spell Damage while wielding a Martial Weapon").unwrap();
    assert!(spell_martial.is_complete());
    assert_eq!(spell_martial.mods[0].name.as_str(), "Damage");
    assert_eq!(spell_martial.mods[0].flags, ModFlags::SPELL);
    assert_eq!(
        spell_martial.mods[0].tags,
        vec![ModTag::condition("UsingMartialWeapon", false)]
    );

    let periodic_glory =
        parse_mod("Skills which require Glory generate 1 Glory every 2 seconds").unwrap();
    assert!(periodic_glory.is_complete());
    assert_eq!(periodic_glory.mods.len(), 1);
    assert_eq!(periodic_glory.mods[0].name.as_str(), "GloryPerTwoSeconds");
    assert_eq!(periodic_glory.mods[0].mod_type, ModType::Base);
    assert_eq!(periodic_glory.mods[0].value, ModValue::Number(1.0));
    assert_eq!(
        periodic_glory.mods[0].tags,
        vec![ModTag::SkillTypes(
            crate::support::test_skill_type_table()
                .from_name("CanGainGlory")
                .unwrap()
        )]
    );

    // PassiveSkills.aftershock7 (your_slam_aftershock_chance_%).
    let aftershock =
        parse_mod("5% Surpassing chance for Slam Skills you use yourself to cause an Aftershock")
            .unwrap();
    assert!(aftershock.is_complete());
    assert_eq!(aftershock.mods.len(), 1);
    let chance = &aftershock.mods[0];
    assert_eq!(chance.name.as_str(), "AftershockChance");
    assert_eq!(chance.mod_type, ModType::Base);
    assert_eq!(chance.value, ModValue::Number(5.0));
    assert_eq!(chance.tags, vec![ModTag::condition("SelfUsedSlam", false)]);

    // PassiveSkills.AscendancyDuelist1ThreeWeaponSetsNode_ (enable_third_weapon_set).
    let weapon_set = parse_mod("Gain an additional Weapon Set").unwrap();
    assert!(weapon_set.is_complete());
    assert_eq!(weapon_set.mods.len(), 1);
    assert_eq!(weapon_set.mods[0].name.as_str(), "AdditionalWeaponSet");
    assert_eq!(weapon_set.mods[0].mod_type, ModType::Flag);
    assert_eq!(weapon_set.mods[0].value, ModValue::Bool(true));

    for no_op_line in [
        "Enables a set of passives associated with the selected Skill",
        "Select a Skill learned from your time with a Warband",
        "Select a Warband to reveal new Passive Skills",
        "Select a clever trick learned in your youth",
        "Select 1 free Weapon Mastery for each Weapon Set",
    ] {
        let out = parse_mod(no_op_line).unwrap();
        assert!(out.is_complete(), "{no_op_line}: {out:?}");
        assert!(out.mods.is_empty(), "{no_op_line}: {out:?}");
    }
}

#[test]
fn season_1_0_batch_2a_skill_type_and_mechanic_rules_parse_cleanly() {
    let table = crate::support::test_skill_type_table();
    let skill_type_tag = |name: &str| ModTag::SkillTypes(table.from_name(name).unwrap());

    let ballista = parse_mod("+1 to Ballista Totem Limit").unwrap();
    assert!(ballista.is_complete());
    assert_eq!(ballista.mods[0].name.as_str(), "ActiveBallistaLimit");
    assert_eq!(ballista.mods[0].mod_type, ModType::Base);
    assert_eq!(ballista.mods[0].value, ModValue::Number(1.0));
    assert_eq!(
        ballista.mods[0].tags,
        vec![skill_type_tag("TotemsAreBallistae")]
    );

    let melee_totem =
        parse_mod("+1 to maximum number of Summoned Totems which use Melee Attacks").unwrap();
    assert!(melee_totem.is_complete());
    assert_eq!(melee_totem.mods[0].name.as_str(), "ActiveTotemLimit");
    assert_eq!(melee_totem.mods[0].mod_type, ModType::Base);
    assert_eq!(melee_totem.mods[0].value, ModValue::Number(1.0));
    assert_eq!(
        melee_totem.mods[0].flags,
        ModFlags::ATTACK | ModFlags::MELEE
    );

    let mana_leech = parse_mod("Leech Mana 10% faster").unwrap();
    assert!(mana_leech.is_complete());
    assert_eq!(mana_leech.mods[0].name.as_str(), "ManaLeechRate");
    assert_eq!(mana_leech.mods[0].mod_type, ModType::Inc);
    assert_eq!(mana_leech.mods[0].value, ModValue::Number(10.0));

    let warcry_cd = parse_mod("Warcries do not expend their Cooldown when used").unwrap();
    assert!(warcry_cd.is_complete());
    assert_eq!(warcry_cd.mods[0].name.as_str(), "CooldownBypass");
    assert_eq!(warcry_cd.mods[0].mod_type, ModType::Flag);
    assert_eq!(warcry_cd.mods[0].value, ModValue::Bool(true));
    assert_eq!(warcry_cd.mods[0].tags, vec![skill_type_tag("Warcry")]);

    let falcon =
        parse_mod("1% increased Attack Speed per 20 Dexterity, up to a maximum of 12%").unwrap();
    assert!(falcon.is_complete());
    assert_eq!(falcon.mods[0].name.as_str(), "AttackSpeed");
    assert_eq!(falcon.mods[0].mod_type, ModType::Inc);
    assert_eq!(falcon.mods[0].value, ModValue::Number(1.0));
    assert_eq!(
        falcon.mods[0].tags,
        vec![ModTag::PerStat {
            stat: "Dexterity".into(),
            div: 20.0,
            limit: Some(12.0),
            limit_var: None,
            actor: None,
        }]
    );

    for (line, name, mod_type, val, st) in [
        (
            "Fragment Skills deal 50% increased Damage",
            "Damage",
            ModType::Inc,
            50.0,
            "Fragment",
        ),
        (
            "Fragment Skills have 15% increased Freeze Buildup",
            "EnemyFreezeBuildup",
            ModType::Inc,
            15.0,
            "Fragment",
        ),
        (
            "Fragment Skills have 8% increased Area of Effect",
            "AreaOfEffect",
            ModType::Inc,
            8.0,
            "Fragment",
        ),
        (
            "Fragment Skills fire 1 additional Projectiles",
            "ProjectileCount",
            ModType::Base,
            1.0,
            "Fragment",
        ),
        (
            "Fragment Skills have 30% increased Detonation Time",
            "DetonationTime",
            ModType::Inc,
            30.0,
            "Fragment",
        ),
        (
            "Fragment Skills have 10% reduced Detonation Time",
            "DetonationTime",
            ModType::Inc,
            -10.0,
            "Fragment",
        ),
        (
            "Skills which create Fissures deal 12% increased Damage",
            "Damage",
            ModType::Inc,
            12.0,
            "CreatesFissure",
        ),
        (
            "Skills which create Fissures have 10% increased Duration",
            "Duration",
            ModType::Inc,
            10.0,
            "CreatesFissure",
        ),
        (
            "Hazards have 15% Surpassing Chance to Rearm",
            "RearmChance",
            ModType::Base,
            15.0,
            "Hazard",
        ),
        (
            "Traps have 5% Surpassing Chance to Rearm",
            "RearmChance",
            ModType::Base,
            5.0,
            "ThrowsTrap",
        ),
        (
            "10% Surpassing Chance to create an additional Fissure",
            "AdditionalFissureChance",
            ModType::Base,
            10.0,
            "CreatesFissure",
        ),
        (
            "12% Surpassing Chance for Fissures to Branch an additional time",
            "AdditionalFissureBranchChance",
            ModType::Base,
            12.0,
            "CreatesFissure",
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods[0].name.as_str(), name, "{line}");
        assert_eq!(out.mods[0].mod_type, mod_type, "{line}");
        assert_eq!(out.mods[0].value, ModValue::Number(val), "{line}");
        assert_eq!(out.mods[0].tags, vec![skill_type_tag(st)], "{line}");
    }

    let inv_crit = parse_mod("Invocation Spells have 50% increased Critical Damage Bonus").unwrap();
    assert!(inv_crit.is_complete());
    assert_eq!(inv_crit.mods[0].name.as_str(), "CriticalStrikeMultiplier");
    assert_eq!(inv_crit.mods[0].mod_type, ModType::Inc);
    assert_eq!(inv_crit.mods[0].value, ModValue::Number(50.0));
    assert_eq!(inv_crit.mods[0].flags, ModFlags::SPELL);
    assert_eq!(inv_crit.mods[0].tags, vec![skill_type_tag("Invocation")]);
    let inv_type = CalcConfig::new().with_skill_types(
        crate::support::test_skill_type_table()
            .from_name("Invocation")
            .unwrap(),
    );
    assert!(!inv_crit.mods[0].matches(&inv_type));
    assert!(inv_crit.mods[0].matches(&inv_type.with_flags(ModFlags::SPELL)));

    let freeze_ignited =
        parse_mod("1% increased Freeze Buildup inflicted on Ignited targets").unwrap();
    assert!(freeze_ignited.is_complete());
    assert_eq!(freeze_ignited.mods[0].name.as_str(), "EnemyFreezeBuildup");
    assert_eq!(
        freeze_ignited.mods[0].tags,
        vec![ModTag::condition("EnemyIgnited", false)]
    );

    let sprint_stun =
        parse_mod("Hits taken while Sprinting only cause 35% Heavy Stun buildup").unwrap();
    assert!(sprint_stun.is_complete());
    assert_eq!(sprint_stun.mods.len(), 1);
    assert_eq!(
        sprint_stun.mods[0].name.as_str(),
        "SprintHitHeavyStunBuildup"
    );
    assert_eq!(sprint_stun.mods[0].mod_type, ModType::Override);
    assert_eq!(sprint_stun.mods[0].value.as_number(), Some(35.0));
    assert_eq!(
        sprint_stun.mods[0].tags,
        vec![ModTag::condition("Sprinting", false)]
    );

    let sprint_move = parse_mod("Movement Speed bonus from Sprinting is halved").unwrap();
    assert!(sprint_move.is_complete());
    assert_eq!(sprint_move.mods.len(), 1);
    assert_eq!(sprint_move.mods[0].name.as_str(), "SprintMovementBonus");
    assert_eq!(sprint_move.mods[0].mod_type, ModType::More);
    assert_eq!(sprint_move.mods[0].value.as_number(), Some(-50.0));
    assert_eq!(
        sprint_move.mods[0].tags,
        vec![ModTag::condition("Sprinting", false)]
    );

    for unmodelled in [
        "10% increased Jagged Ground Duration",
        "15% chance to not destroy Corpses when Consuming them",
    ] {
        let out = parse_mod(unmodelled).unwrap();
        assert!(out.is_complete(), "{unmodelled}: {out:?}");
        assert!(out.mods.is_empty(), "{unmodelled}: {out:?}");
    }
}

#[test]
fn season_1_0_boosted_ambushing_and_stealth_rules_parse_cleanly() {
    for (line, name, val, cond) in [
        (
            "Boosted Skills deal 15% increased Damage",
            "Damage",
            15.0,
            "Boosted",
        ),
        (
            "Boosted Skills have 8% increased Area of Effect",
            "AreaOfEffect",
            8.0,
            "Boosted",
        ),
        (
            "20% increased Damage with Ambushing Skills",
            "Damage",
            20.0,
            "AmbushingSkill",
        ),
        (
            "40% increased Critical Damage Bonus with Ambushing Skills",
            "CriticalStrikeMultiplier",
            40.0,
            "AmbushingSkill",
        ),
        (
            "30% increased Critical Hit Chance with Ambushing Skills",
            "CriticalStrikeChance",
            30.0,
            "AmbushingSkill",
        ),
        (
            "20% increased Immobilisation Buildup with Ambushing Skills",
            "EnemyImmobilisationBuildup",
            20.0,
            "AmbushingSkill",
        ),
        (
            "8% increased Movement Speed while in Stealth",
            "MovementSpeed",
            8.0,
            "InStealth",
        ),
        (
            "40% increased Mana Regeneration rate while in Stealth",
            "ManaRegen",
            40.0,
            "InStealth",
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert_eq!(out.mods.len(), 1, "{line}: {out:?}");
        assert_eq!(out.mods[0].name.as_str(), name, "{line}");
        assert_eq!(out.mods[0].mod_type, ModType::Inc, "{line}");
        assert_eq!(out.mods[0].value, ModValue::Number(val), "{line}");
        assert_eq!(
            out.mods[0].tags,
            vec![ModTag::condition(cond, false)],
            "{line}"
        );
    }
}

#[test]
fn mods23_b_rules_and_thorns_base_parse_cleanly() {
    // DMGTHORNSBASE emits canonical PhysicalDamageMin/Max (same names as DMGTHORNS).
    let thorns = parse_mod(
        "Gain Physical Thorns damage equal to 45% of Item Armour on Equipped Body Armour",
    )
    .unwrap();
    assert!(thorns.is_complete(), "{thorns:?}");
    assert_eq!(thorns.mods.len(), 2, "{thorns:?}");
    assert_eq!(thorns.mods[0].name.as_str(), "PhysicalDamageMin");
    assert_eq!(thorns.mods[1].name.as_str(), "PhysicalDamageMax");
    assert_eq!(thorns.mods[0].mod_type, ModType::Base);
    assert!(
        thorns.mods[0].flags.intersects(ModFlags::THORNS),
        "{:?}",
        thorns.mods[0].flags
    );
    assert!(
        thorns.mods[0].tags.iter().any(
            |tag| matches!(tag, ModTag::Multiplier { var, .. } if var == "ArmourOnbodyarmour")
        ),
        "{:?}",
        thorns.mods[0].tags
    );

    // Special rules added in mods23-B.
    for (line, expected_name, expected_type, expected_val) in [
        (
            "If you would lose Energy Shield or Life from taking Damage, Reserve that much Nightguard instead if able",
            "NightguardProtectsLifeAndES",
            ModType::Flag,
            ModValue::Bool(true),
        ),
        (
            "Sacrifice 3% of maximum Energy Shield when you Cast a Spell",
            "SpellCastSacrificeESPercent",
            ModType::Base,
            ModValue::Number(3.0),
        ),
        (
            "Sacrificing Energy Shield does not interrupt Recharge",
            "EnergyShieldSacrificeDoesNotInterruptRecharge",
            ModType::Flag,
            ModValue::Bool(true),
        ),
        (
            "Deflected Hits cannot inflict Bleeding on you",
            "DeflectedHitBleedingImmunity",
            ModType::Flag,
            ModValue::Bool(true),
        ),
        (
            "Deflected Hits cannot inflict Maim on you",
            "DeflectedHitMaimImmunity",
            ModType::Flag,
            ModValue::Bool(true),
        ),
        (
            "Enemies near Enemies you Mark are Blinded",
            "EnemiesNearMarkedAreBlinded",
            ModType::Flag,
            ModValue::Bool(true),
        ),
        (
            "Ignites you cause are reflected back to you",
            "ReflectIgniteToSelf",
            ModType::Flag,
            ModValue::Bool(true),
        ),
        (
            "Ignites you inflict spread to other Enemies that\nstay within 1.5 metres for 1 second",
            "IgniteSpreadDelay",
            ModType::Base,
            ModValue::Number(1.0),
        ),
        (
            "20% reduced Slowing Potency of Debuffs on You if you've used a Charm Recently",
            "SlowEffectOnSelf",
            ModType::Inc,
            ModValue::Number(-20.0),
        ),
        (
            "Critical Hits Break 500 Armour",
            "ArmourBreakOnCrit",
            ModType::Base,
            ModValue::Number(500.0),
        ),
        (
            "Hits with this Weapon always Ignite targets that are on Full Life",
            "AlwaysIgnite",
            ModType::Flag,
            ModValue::Bool(true),
        ),
        (
            "Leech 14.91% of Physical Attack Damage as Life against Ignited Enemies",
            "PhysicalDamageLifeLeech",
            ModType::Base,
            ModValue::Number(14.91),
        ),
        (
            "Targets you Fully Armour Break count as on Full Life",
            "FullArmourBreakCountsAsFullLife",
            ModType::Flag,
            ModValue::Bool(true),
        ),
        (
            "Has +3 to Evasion Rating per 2 player levels",
            "EvasionPerLevel",
            ModType::Base,
            ModValue::Number(3.0),
        ),
    ] {
        let out = parse_mod(line).unwrap();
        assert!(out.is_complete(), "{line}: {out:?}");
        assert!(
            out.mods.iter().any(|m| m.name.as_str() == expected_name
                && m.mod_type == expected_type
                && m.value == expected_val),
            "{line}: got {:?}",
            out.mods
        );
    }

    // Guided Freezing Shrine and Runic Meridians tattoo sockets emit their modeled modifiers.
    let shrine = parse_mod("Grants effect of Guided Freezing Shrine").unwrap();
    assert_eq!(shrine.status, ParseStatus::Parsed);
    assert!(shrine.mods.iter().any(|m| {
        m.name.as_str() == "Condition:HasShrineEffect"
            && m.mod_type == ModType::Flag
            && m.value == ModValue::Bool(true)
    }));
    let shrine_meta = shrine.special_meta.as_ref().expect("shrine special_meta");
    assert_eq!(shrine_meta.entry_id, "guided_shrine_effect");
    assert!(!shrine_meta.no_effect);

    let sockets = parse_mod("• 2 Body Armour sockets").unwrap();
    assert_eq!(sockets.status, ParseStatus::Parsed);
    assert!(sockets.mods.iter().any(|m| {
        m.name.as_str() == "TattooRuneSocketsBodyArmour"
            && m.mod_type == ModType::Base
            && m.value == ModValue::Number(2.0)
    }));
    let sockets_meta = sockets.special_meta.as_ref().expect("sockets special_meta");
    assert_eq!(sockets_meta.entry_id, "runic_meridians_tattoo_sockets");
    assert!(!sockets_meta.no_effect);
}
