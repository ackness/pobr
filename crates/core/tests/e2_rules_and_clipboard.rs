use std::assert_matches;
use std::collections::BTreeSet;
use std::sync::LazyLock;

pub mod common;
use common::{item_with_slots, jewellery, load_pack};
use pobr_core::{
    ClipboardDecoder, LineDecode, LocaleCode, SlotKind, StatSlot, build_default_registry,
    decode_build_code,
};

static DECODER: LazyLock<ClipboardDecoder> =
    LazyLock::new(|| ClipboardDecoder::from_pack(&load_pack()));
static REGISTRY: LazyLock<pobr_core::BindingRegistry> =
    LazyLock::new(|| build_default_registry().expect("binding registry compiles cleanly"));

#[test]
fn e2_registry_builds_without_duplicates_and_catches_partial_unknowns() {
    let reg = &*REGISTRY;
    assert!(reg.single_count() >= 450);
    assert!(reg.multi_count() >= 20);

    // Partial parse honesty: 1 known + 1 unknown slot MUST surface in CoverageGate.
    let pkt = jewellery(
        "ring1",
        &[("base_maximum_life", 80.), ("unknown_future_stat_xyz", 15.)],
    );
    let (effects, gate) = reg.bind_packet(&pkt);
    assert_eq!(effects.len(), 1);
    assert_eq!(gate.modeled_slots, 1);
    assert!(!gate.is_complete());
    assert_eq!(gate.unsupported.len(), 1);
    assert_eq!(gate.unsupported[0].stat_id, "unknown_future_stat_xyz");

    // A new element and step size still need both endpoints on the same skill.
    let roll = |end, step| format!("off_hand_{end}_added_cold_damage_per_{step}_shield_evasion");
    for (lo, hi, pairs) in [(7, 7, 1), (7, 8, 0), (0, 0, 0)] {
        let stats = [(roll("maximum", hi), 4.), (roll("minimum", lo), 2.)];
        let stats = stats.each_ref().map(|(id, v)| (id.as_str(), *v));
        let packet = common::skill_pkt("skill", "future", &stats);
        let (effects, gate) = reg.bind_packet(&packet);
        assert_eq!(effects.len(), pairs);
        assert_eq!(gate.unsupported.len(), 2 - pairs * 2);
        assert_eq!(
            reg.bind_packet(&jewellery("ring", &stats))
                .1
                .unsupported
                .len(),
            2
        );
    }
    // Zero `local_*` stats in the locked game pack may bind to `TargetSel::Player`.
    let pack = load_pack();
    for row in pack.stats.iter().filter(|s| s.id.starts_with("local_")) {
        let (effects, _) = reg.bind_packet(&jewellery("local_probe", &[(&row.id, 10.)]));
        for eff in &effects {
            let player_bound = matches!(
                eff.op,
                pobr_core::EffectOp::Mod {
                    target: pobr_core::TargetSel::Player,
                    ..
                } | pobr_core::EffectOp::AddDamageRange {
                    target: pobr_core::TargetSel::Player,
                    ..
                } | pobr_core::EffectOp::ConvertOrGain {
                    target: pobr_core::TargetSel::Player,
                    ..
                }
            );
            assert!(
                !player_bound,
                "local_* stat {} must never bind to TargetSel::Player: {:?}",
                row.id, eff.op
            );
        }
    }
}

#[test]
fn e2_domain1_item_subset_meets_95pct_real_coverage_and_csd_disambiguates() {
    let pack = load_pack();
    let reg = &*REGISTRY;

    // Measure every prefix and suffix. Audited non-combat rows stay outside the combat denominator.
    let mut rows_total = 0usize;
    let mut rows_s0_only = 0usize;
    let mut rows_modeled = 0usize;
    let mut combos_all: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut combos_s0_only: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut combos_modeled: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut unmapped_stats: BTreeSet<String> = BTreeSet::new();

    for m in pack
        .mods
        .iter()
        .filter(|m| m.domain == 1 && matches!(m.generation_type, 1 | 2))
    {
        rows_total += 1;
        let combo_key: Vec<String> = m.stats.iter().map(|s| s.stat_id.clone()).collect();
        combos_all.insert(combo_key.clone());
        let slots = m
            .stats
            .iter()
            .map(|s| StatSlot {
                stat_id: s.stat_id.clone(),
                value: f64::from(s.max),
                is_local: s.is_local,
            })
            .collect();
        let pkt = item_with_slots(&m.id, SlotKind::Unknown, slots);
        let (_effects, gate) = reg.bind_packet(&pkt);
        for u in &gate.unsupported {
            unmapped_stats.insert(u.stat_id.clone());
        }
        if gate.is_complete() {
            if gate.modeled_slots == 0 && gate.no_combat_slots > 0 {
                rows_s0_only += 1;
                combos_s0_only.insert(combo_key);
            } else {
                rows_modeled += 1;
                combos_modeled.insert(combo_key);
            }
        }
    }

    let eligible_rows = rows_total - rows_s0_only;
    let eligible_combos = combos_all.len() - combos_s0_only.len();
    eprintln!(
        "E2 COVERAGE: rows={rows_modeled}/{eligible_rows} ({:.2}%, S0={rows_s0_only}) | combos={}/{eligible_combos} ({:.2}%, S0={}) | unmapped_distinct_stats={} {:?}",
        rows_modeled as f64 * 100.0 / eligible_rows as f64,
        combos_modeled.len(),
        combos_modeled.len() as f64 * 100.0 / eligible_combos as f64,
        combos_s0_only.len(),
        unmapped_stats.len(),
        unmapped_stats
    );

    assert!(
        rows_total >= 2700,
        "unexpectedly small Domain=1 mod table: {rows_total}"
    );
    assert!(
        combos_all.len() >= 550,
        "unexpectedly few Domain=1 combos: {}",
        combos_all.len()
    );
    // Strict transparent reporting: rows >= 95% of all Domain=1 rows; combat combos >= 95% of
    // combat-eligible combos, with S0 and unmodeled stats reported transparently.
    assert!(
        rows_modeled * 100 >= rows_total * 95,
        "full-denominator row coverage below 95%: {rows_modeled}/{rows_total}"
    );
    assert!(
        combos_modeled.len() * 100 >= eligible_combos * 95,
        "combat-eligible combo coverage below 95%: {}/{eligible_combos}",
        combos_modeled.len()
    );
    // Identical wording can denote a local or global modifier.
    let unknown = DECODER.decode_line(
        "10% increased Attack Speed",
        LocaleCode::En,
        SlotKind::Unknown,
    );
    assert_matches!(unknown, LineDecode::Ambiguous { ref candidates, .. } if candidates.len() >= 2);

    use SlotKind::{Jewellery, WeaponMain};
    #[rustfmt::skip]
    let cases = [
        ("10% increased Attack Speed", WeaponMain, "local_attack_speed_+%", 10.),
        ("10% increased Attack Speed", Jewellery, "attack_speed_+%", 10.),
        ("10% reduced Attack Speed", Jewellery, "attack_speed_+%", -10.),
        ("Fire Resistance is 30%", Jewellery, "fire_damage_resistance_is_%", 30.),
        ("Monster Level: 80", SlotKind::Unknown, "map_item_level_override", 80.),
        ("Gain a Power Charge every 3 seconds while Sprinting", Jewellery, "gain_a_power_charge_every_x_ms_while_sprinting", 3000.),
        ("-1 second to base Energy Shield Recharge delay", Jewellery, "energy_shield_recharge_starts_X_ms_sooner", 1000.),
        ("Flasks gain 0.62 charges per Second", Jewellery, "generate_x_charges_for_any_flask_per_minute", 37.),
    ];
    for (line, slot, stat, raw) in cases {
        let LineDecode::Resolved(c) = DECODER.decode_line(line, LocaleCode::En, slot) else {
            panic!("expected unique match for {line}");
        };
        assert_eq!(c.stat_ids, [stat]);
        assert_eq!(c.any_local, slot == WeaponMain);
        assert_eq!(c.slots[0].value, raw);
    }
    let unknown_ward = DECODER.decode_line(
        "+300 to maximum Runic Ward",
        LocaleCode::En,
        SlotKind::Unknown,
    );
    assert_matches!(unknown_ward, LineDecode::Ambiguous { ref candidates, .. } if candidates.len() >= 2);
    for (slot, stat, is_local) in [
        (SlotKind::WeaponMain, "base_maximum_ward", false),
        (SlotKind::WeaponOff, "base_maximum_ward", false),
        (Jewellery, "base_maximum_ward", false),
        (SlotKind::Armour, "local_ward", true),
        (SlotKind::Shield, "local_ward", true),
    ] {
        let LineDecode::Resolved(c) =
            DECODER.decode_line("+300 to maximum Runic Ward", LocaleCode::En, slot)
        else {
            panic!("expected unique ward decode for {slot:?}");
        };
        assert_eq!(c.stat_ids, [stat]);
        assert_eq!(c.any_local, is_local);
        assert_eq!(c.slots[0].value, 300.);
    }
    let line = "Hitting a Bleeding target Ruptures 1 second of Bleeding, reduced by 25% while dual wielding";
    let LineDecode::Resolved(c) = DECODER.decode_line(line, LocaleCode::En, Jewellery) else {
        panic!("expected two independently scaled stats");
    };
    assert_eq!(
        c.slots.iter().map(|s| s.value).collect::<Vec<_>>(),
        [1000., -25.]
    );
}

#[test]
fn multiline_mods_use_complete_native_branches_and_keep_the_next_roll() {
    let read = |s: &str| {
        DECODER
            .decode_block(s, LocaleCode::En, SlotKind::Jewel)
            .unwrap()
    };
    let wind = "Wind Skills which can be boosted by Elemental Ground Surfaces have:\n\
        41% chance to count as being boosted by Ignited Ground,\n\
        38% chance to count as being boosted by Shocked Ground,\n\
        26% chance to count as being boosted by Chilled Ground";
    let jewel = "Remembrancing 4012 songworthy deeds by the line of Vorana\nPassives in radius are Conquered by the Kalguur";
    for (text, values) in [(wind, [41., 38., 26.]), (jewel, [6., 4012., 1.])] {
        let rows = read(&format!("{text}\n+9 to maximum Life"));
        let [LineDecode::Resolved(first), LineDecode::Resolved(last)] = rows.as_slice() else {
            panic!("{rows:?}");
        };
        assert_eq!(
            first.slots.iter().map(|s| s.value).collect::<Vec<_>>(),
            values
        );
        assert_eq!(last.stat_ids, ["base_maximum_life"]);
        assert_eq!(first.source_lines, Some(text.lines().count()));
        assert_eq!(last.source_lines, None);
        if text == jewel {
            let item = item_with_slots("historic", SlotKind::Jewel, first.slots.clone());
            let (_, gate) = REGISTRY.bind_packet(&item);
            assert!(!gate.is_complete());
            assert!(gate.unsupported.is_empty(), "{gate:?}");
            assert_eq!(gate.excluded.len(), first.slots.len(), "{gate:?}");
            assert!(
                gate.excluded
                    .iter()
                    .all(|u| u.reason == "unmodeled_alternate_tree"),
                "{gate:?}"
            );
        }
    }
    let pair = "Allies in your Presence gain 25% of the total Armour on your equipped Armour Items\n\
        Allies in your Presence gain 25% of the total Evasion on your equipped Armour Items";
    for roll in [25., 0.] {
        let text = pair.replace("25%", &format!("{roll}%"));
        assert_matches!(read(&text).as_slice(), [LineDecode::Resolved(c)] if c.slots.len() == 1 && c.slots[0].value == roll);
    }
    for split in [
        pair.replace('\n', "\n--------\n"),
        pair.replace('\n', "\n\n"),
        pair.replace("25% of the total Evasion", "33% of the total Evasion"),
        pair.replacen("25%", "0%", 1),
    ] {
        assert_matches!(
            read(&split).as_slice(),
            [LineDecode::Unmatched { .. }, LineDecode::Unmatched { .. }]
        );
    }

    // Templates with an official internal `\n\n` match both raw clipboard and blank-stripped forms,
    // without letting ordinary single-newline templates cross blank lines above.
    let overgrown_raw = "Your Melee Totems can be Overgrown\n\n\
        Skills used by Overgrown Totems have:\n\
        •Fissures Branch an additional time\n\
        •Strikes deal Splash Damage\n\
        •Slams have 20% chance to cause an additional Aftershock";
    let overgrown_compact = overgrown_raw.replace("\n\n", "\n");
    for (body, expected_lines) in [(overgrown_raw, 6), (overgrown_compact.as_str(), 5)] {
        let rows = read(&format!("{body}\n+9 to maximum Life"));
        let [LineDecode::Resolved(first), LineDecode::Resolved(last)] = rows.as_slice() else {
            panic!("expected overgrown + life to decode cleanly: {rows:?}");
        };
        assert_eq!(first.stat_ids, ["melee_totems_are_overgrown"]);
        assert_eq!(first.source_lines, Some(expected_lines));
        assert_eq!(last.stat_ids, ["base_maximum_life"]);
        assert_eq!(last.slots[0].value, 9.);
    }
    let broken_divider = overgrown_raw.replace("\n\n", "\n--------\n");
    assert!(
        read(&broken_divider)
            .iter()
            .all(|r| matches!(r, LineDecode::Unmatched { .. }))
    );

    // Unsigned vs signed `:+` disambiguation holds even before knowing the slot.
    for slot in [SlotKind::Jewellery, SlotKind::Unknown] {
        assert_matches!(
            DECODER.decode_line("Has 1 Charm Slot", LocaleCode::En, slot),
            LineDecode::Resolved(c) if c.stat_ids == ["local_charm_slots"] && c.slots[0].value == 1.
        );
        assert_matches!(
            DECODER.decode_line("Has +1 Charm Slot", LocaleCode::En, slot),
            LineDecode::Resolved(c) if c.stat_ids == ["local_additional_charm_slots"] && c.slots[0].value == 1.
        );
    }

    // Both marked-enemy critical chance stat IDs decode cleanly and bind to identical ops.
    let marked_line = DECODER.decode_line(
        "17% increased Critical Hit Chance against Marked Enemy",
        LocaleCode::En,
        SlotKind::Jewellery,
    );
    let LineDecode::Resolved(marked_cand) = marked_line else {
        panic!("expected marked enemy crit line to resolve: {marked_line:?}");
    };
    assert_eq!(
        marked_cand.stat_ids,
        ["critical_strike_chance_+%_against_enemies_marked_by_you"]
    );
    let (ops_marked_by_you, gate_marked_by_you) = REGISTRY.bind_packet(&item_with_slots(
        "m1",
        SlotKind::Jewellery,
        marked_cand.slots,
    ));
    let (ops_vs_marked, gate_vs_marked) = REGISTRY.bind_packet(&item_with_slots(
        "m2",
        SlotKind::Jewellery,
        vec![pobr_core::StatSlot {
            stat_id: "critical_strike_chance_+%_vs_marked_enemies".into(),
            value: 17.,
            is_local: false,
        }],
    ));
    assert!(gate_marked_by_you.is_complete() && gate_vs_marked.is_complete());
    assert_eq!(ops_marked_by_you.len(), 1);
    assert_eq!(ops_marked_by_you[0].op, ops_vs_marked[0].op);

    // PoB2 XML `<Item>` preserves raw `\n\n` templates without crossing `--------` or letting
    // ordinary single-newline templates bridge blank lines (nor bare `Bonded:` lines).
    let pack = load_pack();
    let import_xml = |body: &str| {
        let xml = format!(
            "<PathOfBuilding2><Build level=\"90\" className=\"Warrior\"/><Tree activeSpec=\"1\"><Spec treeVersion=\"0_1\" nodes=\"\"/></Tree><Items activeItemSet=\"1\"><Item id=\"1\">Rarity: UNIQUE\nTest Robe\nVile Robe\nEnergy Shield: 100\nSockets: S\nRune: Fox Idol\nImplicits: 0\n{body}</Item><ItemSet id=\"1\"><Slot name=\"Body Armour\" itemId=\"1\"/></ItemSet></Items></PathOfBuilding2>"
        );
        pobr_core::import_build_code(
            &pobr_core::build_export::encode_pob_xml(&xml).unwrap(),
            Some(&pack),
            Some(&DECODER),
        )
        .unwrap()
    };
    let ok_xml = import_xml(&format!("Bonded:\n{overgrown_raw}\n+9 to maximum Life"));
    assert!(
        ok_xml.build.import_unsupported.is_empty(),
        "{:?}",
        ok_xml.build.import_unsupported
    );
    assert!(
        ok_xml
            .build
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .any(|s| s.stat_id == "melee_totems_are_overgrown")
    );
    let broken_xml = import_xml(&broken_divider);
    assert!(!broken_xml.build.import_unsupported.is_empty());
    let split_pair_xml = import_xml(&pair.replace('\n', "\n\n"));
    assert_eq!(split_pair_xml.build.import_unsupported.len(), 2);
    let interleaved_split = import_xml(&pair.replace('\n', "\n{prefix}+9 to maximum Life\n\n"));
    assert_eq!(interleaved_split.build.import_unsupported.len(), 2);

    // Client input-queue / facing-angle action metadata on skill constant_stats is S0 NoCombatEffect.
    for meta_stat in [
        "action_allowed_queue_time_override_ms",
        "action_required_target_facing_angle_tolerance_degrees",
    ] {
        let pkt = item_with_slots(
            "meta",
            SlotKind::Unknown,
            vec![pobr_core::StatSlot {
                stat_id: meta_stat.into(),
                value: 60.,
                is_local: false,
            }],
        );
        let (ops, gate) = REGISTRY.bind_packet(&pkt);
        assert!(
            ops.is_empty() && gate.is_complete() && gate.no_combat_slots == 1,
            "{meta_stat}: {gate:?}"
        );
    }
}

#[test]
fn e2_pre_allocation_input_bounds_reject_oversized_or_corrupt_inputs() {
    let decoder = ClipboardDecoder::default();
    let huge = "a".repeat(pobr_core::clipboard::MAX_CLIPBOARD_BYTES + 1);
    assert!(
        decoder
            .decode_block(&huge, LocaleCode::En, SlotKind::Unknown)
            .is_err()
    );
    let many = "a\n".repeat(pobr_core::clipboard::MAX_CLIPBOARD_LINES + 1);
    assert!(
        decoder
            .decode_block(&many, LocaleCode::En, SlotKind::Unknown)
            .is_err()
    );

    let huge_code = "A".repeat(pobr_core::build_code::MAX_ENCODED_BYTES + 1);
    assert!(decode_build_code(&huge_code).is_err());
    assert!(decode_build_code("").is_err());
    assert!(decode_build_code("!!!not-base64!!!").is_err());
}

#[test]
fn local_attack_chain_chance_is_self_item_and_isolated_per_hand() {
    use pobr_core::{
        AggMode, BuildSpec, MetricId::*, ModKey, ProjectilePath, ProjectileStat, SourceDomain,
        TagMask, TargetSel, WeaponSpec,
    };

    assert!(
        ModKey::Projectile(ProjectileStat::ChainChance).is_executed_on(
            TargetSel::SelfItem,
            AggMode::Base,
            TagMask::ATTACK
        )
    );
    assert!(
        !ModKey::Projectile(ProjectileStat::ChainChance).is_executed_on(
            TargetSel::SelfItem,
            AggMode::Inc,
            TagMask::ATTACK
        )
    );
    assert!(
        !ModKey::Projectile(ProjectileStat::ChainChance).is_executed_on(
            TargetSel::SelfItem,
            AggMode::Base,
            TagMask::NONE
        )
    );

    let make_proj = |weapons: Vec<WeaponSpec>| {
        let mut b = BuildSpec {
            weapons,
            active_skill_types: vec!["Attack".into(), "Projectile".into()],
            ..Default::default()
        };
        b.scenario.projectile = Some(ProjectilePath::default());
        b
    };

    // 1. Single weapon with local_additional_attack_chain_chance_% resolves cleanly.
    let mut single = make_proj(vec![common::main_hand(100., 1., 5.)]);
    single.packets.push(common::local_roll(
        "mh_chain",
        SlotKind::WeaponMain,
        "local_additional_attack_chain_chance_%",
        35.,
    ));
    let r_single = common::checked(common::eval_build(single.clone(), &[MainHandAvgHit]));
    common::approx(r_single.skill_use["chain_chance_pct"], 35.);

    // Missing projectile scenario reports baseline chain chance without requiring a path.
    let mut no_path = single.clone();
    no_path.scenario.projectile = None;
    let r_no_path = common::checked(common::eval_build(no_path, &[MainHandAvgHit]));
    common::approx(r_no_path.skill_use["chain_chance_pct"], 35.);

    // Non-weapon slot (armour / passive) fails closed as unexecuted_mod_key.
    let mut bad_slot = make_proj(vec![common::main_hand(100., 1., 5.)]);
    bad_slot.packets.push(common::item_pkt(
        "armour_chain",
        SlotKind::Armour,
        &[("local_additional_attack_chain_chance_%", 50., true)],
    ));
    common::assert_rejected_stat(
        &common::eval_build(bad_slot, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "local_additional_attack_chain_chance_%",
    );

    // Spell skill fails closed even on an equipped weapon.
    let mut spell_b = single;
    spell_b.spell_base = Some(common::spell(&[pobr_core::DamageType::Lightning], 100.));
    spell_b.active_skill_types = vec!["Spell".into(), "Projectile".into()];
    common::assert_rejected_stat(
        &common::eval_build(spell_b, &[MainHandAvgHit]),
        "unexecuted_mod_key",
        "local_additional_attack_chain_chance_%",
    );

    // 2. Dual-wield isolation: each hand keeps its own local chain chance.
    let oh = WeaponSpec {
        slot: SlotKind::WeaponOff,
        base_phys_min: 100.,
        base_phys_max: 100.,
        base_aps: 1.,
        base_crit_pct: 5.,
        ..Default::default()
    };
    let mut dw_mh_only = make_proj(vec![common::main_hand(100., 1., 5.), oh.clone()]);
    dw_mh_only.packets.push(common::local_roll(
        "mh_chain",
        SlotKind::WeaponMain,
        "local_additional_attack_chain_chance_%",
        100.,
    ));
    let r_mh = common::checked(common::eval_build(dw_mh_only, &[MainHandAvgHit]));
    common::approx(r_mh.skill_use["chain_chance_pct"], 100.);
    assert!(!r_mh.skill_use.contains_key("off_hand_chain_chance_pct"));

    let mut dw_oh_only = make_proj(vec![common::main_hand(100., 1., 5.), oh.clone()]);
    dw_oh_only.packets.push(common::local_roll(
        "oh_chain",
        SlotKind::WeaponOff,
        "local_additional_attack_chain_chance_%",
        60.,
    ));
    let r_oh = common::checked(common::eval_build(dw_oh_only, &[MainHandAvgHit]));
    assert!(!r_oh.skill_use.contains_key("chain_chance_pct"));
    common::approx(r_oh.skill_use["off_hand_chain_chance_pct"], 60.);

    let mut dw_both = make_proj(vec![common::main_hand(100., 1., 5.), oh]);
    dw_both.packets.extend([
        common::local_roll(
            "mh_chain",
            SlotKind::WeaponMain,
            "local_additional_attack_chain_chance_%",
            40.,
        ),
        common::local_roll(
            "oh_chain",
            SlotKind::WeaponOff,
            "local_additional_attack_chain_chance_%",
            25.,
        ),
        common::nonlocal_pkt(
            "global_chain",
            SourceDomain::Passive,
            &[("base_additional_chain_chance_%", 10.)],
        ),
    ]);
    let r_both = common::checked(common::eval_build(dw_both, &[MainHandAvgHit]));
    common::approx(r_both.skill_use["chain_chance_pct"], 50.);
    common::approx(r_both.skill_use["off_hand_chain_chance_pct"], 35.);
}

#[test]
fn fox_idol_pob_and_web_paths_reject_forged_idol_bonded_and_excess_markers() {
    use pobr_core::{
        Augments, BuildSpec, MetricId::*, Provenance, SourceDomain, SourcePacket,
        build_export::encode_pob_xml, import_build_code,
    };

    let pack = load_pack();
    let decoder = &*DECODER;
    const VILE_ROBE: &str = "Metadata/Items/Armours/BodyArmours/FourBodyInt3Endgame";
    const NON_FOX: &str = "local_non_fox_idols_gain_additional_socketable_mods";

    let import_chest = |raw: &str| {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="90" className="Witch"/><Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree><Items activeItemSet="1"><Item id="1">{raw}</Item><ItemSet id="1"><Slot name="Body Armour" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
        );
        let code = encode_pob_xml(&xml).unwrap();
        import_build_code(&code, Some(&pack), Some(decoder)).unwrap()
    };

    // 1. PoB Build Code: 1x Fox Idol with 2x NON_FOX_IDOLS lines (no control stat) must fail closed.
    let dup_pob = "Rarity: RARE\nBad Fox Robe\nVile Robe\nEnergy Shield: 500\nSockets: S\nRune: Fox Idol\nImplicits: 2\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\n+50 to maximum Energy Shield";
    let dup_imp = import_chest(dup_pob);
    let dup_r = common::eval_pack(&pack, dup_imp.build, &[MaxEs]);
    common::assert_reason(&dup_r, "unverified_socket_grants");

    // 2. PoB Build Code: 2x Fox Idol + 2x NON_FOX_IDOLS (no control stat) normalizes cleanly.
    let twin_pob = "Rarity: RARE\nTwin Fox Robe\nVile Robe\nEnergy Shield: 500\nSockets: S S\nRune: Fox Idol\nRune: Fox Idol\nImplicits: 2\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\n+50 to maximum Energy Shield";
    let twin_imp = import_chest(twin_pob);
    assert!(twin_imp.build.import_unsupported.is_empty());
    common::checked(common::eval_pack(&pack, twin_imp.build, &[MaxEs]));

    // 3. PoB Build Code: valid Fox Idol + Hawk Idol round-trips through JSON with +12% ColdRes.
    let valid_pob = "Rarity: RARE\nFox Hawk Robe\nVile Robe\nEnergy Shield: 500\nSockets: S S\nRune: Fox Idol\nRune: Hawk Idol\nImplicits: 4\n{enchant}{rune}10% increased Deflection Rating\n{enchant}{rune}Bonded: +5% to Quality of all Skills\n{enchant}{rune}Bonded: +12% to Cold Resistance\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\n+50 to maximum Energy Shield";
    let valid_imp = import_chest(valid_pob);
    let r_valid = common::checked(common::eval_pack(
        &pack,
        valid_imp.build.clone(),
        &[ColdRes],
    ));
    common::approx(r_valid.metrics[&ColdRes], -60. + 12.);
    let rt_build: BuildSpec =
        serde_json::from_str(&serde_json::to_string(&valid_imp.build).unwrap()).unwrap();
    let r_rt = common::checked(common::eval_pack(&pack, rt_build, &[ColdRes]));
    common::approx(r_rt.metrics[&ColdRes], -60. + 12.);

    // 4. Web packet path: forged `idol_bonded: true` on Hawk-Idol-only robe fails closed,
    //    and 1x Fox Idol + 2x NON_FOX_IDOLS without control stats also fails closed.
    let forged_aug: Augments =
        serde_json::from_str(r#"{"names":["Hawk Idol"],"idol_bonded":true}"#).unwrap();
    let forged_web = BuildSpec {
        equipped_bases: vec![(SlotKind::Armour, VILE_ROBE.into())],
        skip_base_implicits: true,
        packets: vec![SourcePacket {
            domain: SourceDomain::Clipboard {
                locale: LocaleCode::En,
                slot: SlotKind::Armour,
            },
            provenance: Provenance {
                entity_id: VILE_ROBE.into(),
                augments: Some(Box::new(forged_aug)),
                ..Default::default()
            },
            ..common::item_pkt(
                "ui_slot:bodyarmour",
                SlotKind::Armour,
                &[("deflection_rating_+%", 10., false)],
            )
        }],
        ..Default::default()
    };
    let r_forged = common::eval_pack(&pack, forged_web, &[ColdRes]);
    common::assert_reason(&r_forged, "unverified_socket_grants");
    common::approx(r_forged.metrics[&ColdRes], 0.);

    let mut fox_aug = Augments::default();
    fox_aug.names = vec!["Fox Idol".into()];
    let dup_web = BuildSpec {
        equipped_bases: vec![(SlotKind::Armour, VILE_ROBE.into())],
        skip_base_implicits: true,
        packets: vec![
            SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: LocaleCode::En,
                    slot: SlotKind::Armour,
                },
                provenance: Provenance {
                    entity_id: VILE_ROBE.into(),
                    augments: Some(Box::new(fox_aug)),
                    ..Default::default()
                },
                ..common::item_pkt(
                    "ui_slot:bodyarmour",
                    SlotKind::Armour,
                    &[("base_maximum_energy_shield", 50., false)],
                )
            },
            SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: LocaleCode::En,
                    slot: SlotKind::Armour,
                },
                provenance: Provenance {
                    entity_id: VILE_ROBE.into(),
                    mod_tags: Some("".into()),
                    ..Default::default()
                },
                ..common::item_pkt(
                    "ui_slot:bodyarmour_rune",
                    SlotKind::Armour,
                    &[(NON_FOX, 1., true), (NON_FOX, 1., true)],
                )
            },
        ],
        ..Default::default()
    };
    let r_dup_web = common::eval_pack(&pack, dup_web, &[MaxEs]);
    common::assert_reason(&r_dup_web, "unverified_socket_grants");

    // 5. Duplicate already-normalized Fox + Hawk `provenance.augments` across `ui_slot:bodyarmour`
    //    and `ui_slot:bodyarmour_rune` fails closed with `unverified_socket_grants` (never doubling ColdRes).
    let norm_fox_hawk: Augments =
        serde_json::from_str(r#"{"names":["Fox Idol","Hawk Idol"],"idol_bonded":true}"#).unwrap();
    let single_norm_web = BuildSpec {
        equipped_bases: vec![(SlotKind::Armour, VILE_ROBE.into())],
        skip_base_implicits: true,
        packets: vec![
            SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: LocaleCode::En,
                    slot: SlotKind::Armour,
                },
                provenance: Provenance {
                    entity_id: VILE_ROBE.into(),
                    augments: Some(Box::new(norm_fox_hawk.clone())),
                    ..Default::default()
                },
                ..common::item_pkt(
                    "ui_slot:bodyarmour",
                    SlotKind::Armour,
                    &[("base_maximum_energy_shield", 50., false)],
                )
            },
            SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: LocaleCode::En,
                    slot: SlotKind::Armour,
                },
                provenance: Provenance {
                    entity_id: VILE_ROBE.into(),
                    mod_tags: Some("".into()),
                    ..Default::default()
                },
                ..common::item_pkt(
                    "ui_slot:bodyarmour_rune",
                    SlotKind::Armour,
                    &[("deflection_rating_+%", 10., false)],
                )
            },
        ],
        ..Default::default()
    };
    let single_rt: BuildSpec =
        serde_json::from_str(&serde_json::to_string(&single_norm_web).unwrap()).unwrap();
    let r_single_norm = common::checked(common::eval_pack(&pack, single_rt, &[ColdRes]));
    common::approx(r_single_norm.metrics[&ColdRes], 12.);

    let mut dup_norm_web = single_norm_web;
    dup_norm_web.packets[1].provenance.augments = Some(Box::new(norm_fox_hawk));
    let r_dup_norm = common::eval_pack(&pack, dup_norm_web, &[ColdRes]);
    assert!(!r_dup_norm.complete);
    common::assert_reason(&r_dup_norm, "unverified_socket_grants");
    common::approx(r_dup_norm.metrics[&ColdRes], 0.);

    // 6. Forged `as_if: "body_armour"` (or `soul_core_as_well: "gloves"`) on an Omen Sceptre fails closed,
    //    whereas legitimate Atziri's Splendour (`Sacrificial Regalia`) and The Bringer of Rain (`Decorated Helm`)
    //    remain `complete == true` across direct evaluation and JSON round-trip.
    const OMEN_SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1";
    for forged_json in [
        r#"{"names":["Fox Idol","Hawk Idol"],"idol_bonded":true,"as_if":"body_armour"}"#,
        r#"{"names":["Soul Core of Azcapa"],"soul_core_as_well":"gloves"}"#,
    ] {
        let forged_sceptre_aug: Augments = serde_json::from_str(forged_json).unwrap();
        let sceptre_forged = BuildSpec {
            equipped_bases: vec![(SlotKind::WeaponMain, OMEN_SCEPTRE.into())],
            skip_base_implicits: true,
            packets: vec![SourcePacket {
                domain: SourceDomain::Clipboard {
                    locale: LocaleCode::En,
                    slot: SlotKind::WeaponMain,
                },
                provenance: Provenance {
                    entity_id: OMEN_SCEPTRE.into(),
                    augments: Some(Box::new(forged_sceptre_aug)),
                    ..Default::default()
                },
                ..common::item_pkt(
                    "ui_slot:weapon1",
                    SlotKind::WeaponMain,
                    &[("base_spirit", 100., false)],
                )
            }],
            ..Default::default()
        };
        let r_sceptre_forged = common::eval_pack(&pack, sceptre_forged, &[ColdRes]);
        assert!(!r_sceptre_forged.complete);
        common::assert_reason(&r_sceptre_forged, "unverified_socket_grants");
        common::approx(r_sceptre_forged.metrics[&ColdRes], 0.);
    }

    let spl_pob = "Rarity: UNIQUE\nAtziri's Splendour\nSacrificial Regalia\nArmour: 300\nEvasion: 300\nEnergy Shield: 700\nSockets: S S\nRune: Soul Core of Azcapa\nRune: Soul Core of Azcapa\nImplicits: 1\n{enchant}{rune}20% increased Quantity of Gold Dropped by Slain Enemies\nThis item gains bonuses from Socketed Soul Cores as though it was also Gloves";
    let spl_imp = import_chest(spl_pob);
    assert!(spl_imp.build.import_unsupported.is_empty());
    let spl_rt: BuildSpec =
        serde_json::from_str(&serde_json::to_string(&spl_imp.build).unwrap()).unwrap();
    common::checked(common::eval_pack(&pack, spl_rt, &[MaxEs]));

    let bor_pob = "Rarity: UNIQUE\nThe Bringer of Rain\nDecorated Helm\nArmour: 600\nEvasion: 600\nSockets: S S\nRune: Fox Idol\nRune: Hawk Idol\nImplicits: 4\n{enchant}{rune}10% increased Deflection Rating\n{enchant}{rune}Bonded: +5% to Quality of all Skills\n{enchant}{rune}Bonded: +12% to Cold Resistance\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\nCan't use Body Armour\nThis item gains bonuses from Socketed Items as though it was a Body Armour";
    let bor_xml = format!(
        r#"<PathOfBuilding2><Build level="90" className="Warrior"/><Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree><Items activeItemSet="1"><Item id="1">{bor_pob}</Item><ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
    );
    let bor_imp = import_build_code(
        &encode_pob_xml(&bor_xml).unwrap(),
        Some(&pack),
        Some(decoder),
    )
    .unwrap();
    assert!(
        bor_imp.build.import_unsupported.is_empty(),
        "{:?}",
        bor_imp.build.import_unsupported
    );
    let bor_rt: BuildSpec =
        serde_json::from_str(&serde_json::to_string(&bor_imp.build).unwrap()).unwrap();
    let r_bor = common::checked(common::eval_pack(&pack, bor_rt, &[ColdRes]));
    common::approx(r_bor.metrics[&ColdRes], -60. + 12.);

    // 7. Forged same-item_class redirect on a non-Atziri rare Vile Robe fails closed at import
    //    time before mutating socketed rune values.
    let forged_pob = "Rarity: RARE\nForged Robe\nVile Robe\nEnergy Shield: 500\nSockets: S\nRune: Soul Core of Azcapa\nImplicits: 1\n{enchant}{rune}10% increased Quantity of Gold Dropped by Slain Enemies\n100% increased effect of Socketed Augment Items\nThis item gains bonuses from Socketed Soul Cores as though it was also Gloves";
    let forged_imp = import_chest(forged_pob);
    assert!(
        forged_imp
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unverified_socket_grants"),
        "{:?}",
        forged_imp.build.import_unsupported
    );
    let gold_slot = forged_imp
        .build
        .packets
        .iter()
        .flat_map(|p| &p.slots)
        .find(|s| s.stat_id == "gold_+%_from_enemies")
        .expect("forged rune slot preserved unmutated");
    common::approx(gold_slot.value, 10.);

    // 8. Cross-source duplicate chest augments (`import_item_*` + `ui_slot:bodyarmour`) fail closed
    //    without granting or doubling Fox + Hawk ColdRes (`ColdRes` stays -60%).
    let mut mixed_chest_build = valid_imp.build.clone();
    let mixed_fox_hawk: Augments =
        serde_json::from_str(r#"{"names":["Fox Idol","Hawk Idol"],"idol_bonded":true}"#).unwrap();
    mixed_chest_build.packets.push(SourcePacket {
        domain: SourceDomain::Clipboard {
            locale: LocaleCode::En,
            slot: SlotKind::Armour,
        },
        provenance: Provenance {
            entity_id: VILE_ROBE.into(),
            augments: Some(Box::new(mixed_fox_hawk)),
            mod_tags: Some("".into()),
            ..Default::default()
        },
        ..common::item_pkt("ui_slot:bodyarmour", SlotKind::Armour, &[])
    });
    let r_mixed_chest = common::eval_pack(&pack, mixed_chest_build, &[ColdRes]);
    assert!(!r_mixed_chest.complete);
    common::assert_reason(&r_mixed_chest, "unverified_socket_grants");
    common::approx(r_mixed_chest.metrics[&ColdRes], -60.);

    // 9. Missing rarity (`unique: None`) rejects unique-only redirects on `Decorated Helm` and
    //    `Sacrificial Regalia` (`ColdRes` stays -60%), whereas all-consumed empty-marker unique
    //    `The Bringer of Rain` preserves `unique: Some(true)` and passes across JSON round-trip.
    const DECORATED_HELM: &str = "Metadata/Items/Armours/Helmets/FourHelmetStrDex7";
    let bor_no_rarity = "The Bringer of Rain\nDecorated Helm\nArmour: 600\nEvasion: 600\nSockets: S S\nRune: Fox Idol\nRune: Hawk Idol\nImplicits: 4\n{enchant}{rune}10% increased Deflection Rating\n{enchant}{rune}Bonded: +5% to Quality of all Skills\n{enchant}{rune}Bonded: +12% to Cold Resistance\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\nThis item gains bonuses from Socketed Items as though it was a Body Armour";
    let bor_no_rarity_xml = format!(
        r#"<PathOfBuilding2><Build level="90" className="Warrior"/><Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree><Items activeItemSet="1"><Item id="1">{bor_no_rarity}</Item><ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
    );
    let bor_no_rarity_imp = import_build_code(
        &encode_pob_xml(&bor_no_rarity_xml).unwrap(),
        Some(&pack),
        Some(decoder),
    )
    .unwrap();
    assert!(
        bor_no_rarity_imp
            .build
            .import_unsupported
            .iter()
            .any(|u| u.reason == "unverified_socket_grants"),
        "{:?}",
        bor_no_rarity_imp.build.import_unsupported
    );
    let r_bor_no_rarity = common::eval_pack(&pack, bor_no_rarity_imp.build, &[ColdRes]);
    assert!(!r_bor_no_rarity.complete);
    common::assert_reason(&r_bor_no_rarity, "unverified_socket_grants");
    common::approx(r_bor_no_rarity.metrics[&ColdRes], -60.);

    let mut bor_stripped_unique = bor_imp.build.clone();
    for pkt in &mut bor_stripped_unique.packets {
        if pkt.provenance.entity_id == DECORATED_HELM {
            pkt.provenance.unique = None;
        }
    }
    let r_bor_stripped = common::eval_pack(&pack, bor_stripped_unique, &[ColdRes]);
    assert!(!r_bor_stripped.complete);
    common::assert_reason(&r_bor_stripped, "unverified_socket_grants");
    common::approx(r_bor_stripped.metrics[&ColdRes], -60.);

    let bor_all_consumed = "Rarity: UNIQUE\nThe Bringer of Rain\nDecorated Helm\nArmour: 600\nEvasion: 600\nSockets: S\nRune: Fox Idol\nImplicits: 2\n{enchant}{rune}Bonded: +5% to Quality of all Skills\n{enchant}{rune}Other Idols socketed in this item gain the benefits of their Bonded modifiers\nThis item gains bonuses from Socketed Items as though it was a Body Armour";
    let bor_all_consumed_xml = format!(
        r#"<PathOfBuilding2><Build level="90" className="Warrior"/><Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree><Items activeItemSet="1"><Item id="1">{bor_all_consumed}</Item><ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
    );
    let bor_empty_imp = import_build_code(
        &encode_pob_xml(&bor_all_consumed_xml).unwrap(),
        Some(&pack),
        Some(decoder),
    )
    .unwrap();
    assert!(bor_empty_imp.build.import_unsupported.is_empty());
    let bor_marker = bor_empty_imp
        .build
        .packets
        .iter()
        .find(|p| p.provenance.augments.is_some())
        .expect("empty augment marker preserved");
    assert!(bor_marker.slots.is_empty());
    assert_eq!(bor_marker.provenance.unique, Some(true));
    let bor_empty_rt: BuildSpec =
        serde_json::from_str(&serde_json::to_string(&bor_empty_imp.build).unwrap()).unwrap();
    common::checked(common::eval_pack(&pack, bor_empty_rt, &[ColdRes]));

    // 10. Legitimate twin Grasping Rings (`ring: Some(1)` and `Some(2)`) and dual-wield same-base
    //     1H weapons (`WeaponMain` and `WeaponOff`) pass, while claiming two ring slots against
    //     only one equipped Grasping Ring fails closed.
    let twin_ring_pob = "Rarity: RARE\nTwin Grasp\nGrasping Ring\nSockets: S\nRune: Glacial Rune\nImplicits: 2\n{enchant}{rune}+14% to Cold Resistance\nThis item gains bonuses from Socketed Items as though it was Gloves";
    let forgehammer_pob = "Rarity: RARE\nSpirit Hammer\nKalguuran Forgehammer\nSockets: S\nRune: Soul Core of Azcapa\nImplicits: 1\n{enchant}{rune}+15 to Spirit";
    let twin_xml = format!(
        r#"<PathOfBuilding2><Build level="90" className="Warrior"/><Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree><Items activeItemSet="1"><Item id="1">{twin_ring_pob}</Item><Item id="2">{twin_ring_pob}</Item><Item id="3">{forgehammer_pob}</Item><Item id="4">{forgehammer_pob}</Item><ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Ring 2" itemId="2"/><Slot name="Weapon 1" itemId="3"/><Slot name="Weapon 2" itemId="4"/></ItemSet></Items></PathOfBuilding2>"#
    );
    let twin_valid = import_build_code(
        &encode_pob_xml(&twin_xml).unwrap(),
        Some(&pack),
        Some(decoder),
    )
    .unwrap();
    assert!(
        twin_valid.build.import_unsupported.is_empty(),
        "{:?}",
        twin_valid.build.import_unsupported
    );
    let r_twin_valid = common::checked(common::eval_pack(
        &pack,
        twin_valid.build.clone(),
        &[ColdRes, Spirit],
    ));
    common::approx(r_twin_valid.metrics[&ColdRes], -60. + 28.);
    common::approx(r_twin_valid.metrics[&Spirit], 30.);

    // Removing one equipped Grasping Ring base while leaving both ring augment packets fails closed.
    let mut one_ring_base = twin_valid.build;
    let ring_pos = one_ring_base
        .equipped_bases
        .iter()
        .position(|(_, id)| id.contains("/Rings/"))
        .unwrap();
    one_ring_base.equipped_bases.remove(ring_pos);
    let r_one_ring = common::eval_pack(&pack, one_ring_base, &[ColdRes]);
    assert!(!r_one_ring.complete);
    common::assert_reason(&r_one_ring, "unverified_socket_grants");
}

#[test]
fn non_sceptre_weapon_clipboard_spirit_and_socket_scaling_resolve_while_native_and_orphan_fail_closed()
 {
    use pobr_core::{
        Augments, BuildSpec, MetricId::*, Provenance, SourceDomain, SourcePacket,
        build_export::encode_pob_xml, import_build_code,
    };

    let pack = load_pack();
    let decoder = &*DECODER;
    const GIANT_MAUL: &str = "Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace13";
    const STRIKING_SPEAR: &str = "Metadata/Items/Weapons/OneHandWeapons/OneHandSpears/FourSpear12";

    let import_weapon = |raw: &str| {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="90" className="Warrior"/><Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree><Items activeItemSet="1"><Item id="1">{raw}</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
        );
        let code = encode_pob_xml(&xml).unwrap();
        import_build_code(&code, Some(&pack), Some(decoder)).unwrap()
    };

    // 1. Striking Spear implicit `+20 to Spirit` resolves globally via equipped non-sceptre weapon.
    let spear_raw = "Rarity: RARE\nDoom Edge\nStriking Spear\nImplicits: 2\n+20 to Spirit\nGrants Skill: Spear Throw\n+10 to Strength";
    let spear_imp = import_weapon(spear_raw);
    assert!(spear_imp.build.import_unsupported.is_empty());
    common::assert_pack_values(&pack, spear_imp.build, [(Spirit, 20.)]);

    // 2. Anima Quarterstaff implicit `10% increased Spirit` scales global Spirit.
    let qstaff_raw = "Rarity: RARE\nSpirit Staff\nAnima Quarterstaff\nImplicits: 1\n10% increased Spirit\n+10 to Strength";
    let mut qstaff_imp = import_weapon(qstaff_raw);
    assert!(qstaff_imp.build.import_unsupported.is_empty());
    common::add_stat(&mut qstaff_imp.build, "base", "base_spirit", 100.);
    common::assert_pack_values(&pack, qstaff_imp.build, [(Spirit, 110.)]);

    // 3. Giant Maul + 2x Soul Core of Azcapa (no control stat) grants +30 Spirit with zero issues.
    let maul_raw = "Rarity: RARE\nAzcapa Maul\nGiant Maul\nSockets: S S\nRune: Soul Core of Azcapa\nRune: Soul Core of Azcapa\nImplicits: 1\n{enchant}{rune}+30 to Spirit\n+10 to Strength";
    let maul_imp = import_weapon(maul_raw);
    assert!(maul_imp.build.import_unsupported.is_empty());
    common::assert_pack_values(&pack, maul_imp.build, [(Spirit, 30.)]);

    // 4. Giant Maul + Soul Core of Azcapa + 100% increased effect of Socketed Soul Cores:
    //    both PoB Build Code (`normalize`) and Web Clipboard (`normalize_packets`, raw & pre-scaled)
    //    scale accurately (+15 -> +30) with zero `unverified_socket_grants`.
    let maul_scaled_raw = "Rarity: RARE\nScaled Azcapa Maul\nGiant Maul\nSockets: S\nRune: Soul Core of Azcapa\nImplicits: 1\n{enchant}{rune}+15 to Spirit\n100% increased effect of Socketed Soul Cores";
    let maul_scaled_imp = import_weapon(maul_scaled_raw);
    assert!(
        maul_scaled_imp.build.import_unsupported.is_empty(),
        "{:?}",
        maul_scaled_imp.build.import_unsupported
    );
    common::assert_pack_values(&pack, maul_scaled_imp.build, [(Spirit, 30.)]);

    for displayed_val in [15., 30.] {
        let mut sc_aug = Augments::default();
        sc_aug.names = vec!["Soul Core of Azcapa".into()];
        let web_maul = BuildSpec {
            equipped_bases: vec![(SlotKind::WeaponMain, GIANT_MAUL.into())],
            skip_base_implicits: true,
            packets: vec![
                SourcePacket {
                    domain: SourceDomain::Clipboard {
                        locale: LocaleCode::En,
                        slot: SlotKind::WeaponMain,
                    },
                    provenance: Provenance {
                        entity_id: GIANT_MAUL.into(),
                        augments: Some(Box::new(sc_aug)),
                        ..Default::default()
                    },
                    ..common::item_pkt(
                        "ui_slot:weapon1",
                        SlotKind::WeaponMain,
                        &[("local_soul_core_effect_+%", 100., true)],
                    )
                },
                SourcePacket {
                    domain: SourceDomain::Clipboard {
                        locale: LocaleCode::En,
                        slot: SlotKind::WeaponMain,
                    },
                    provenance: Provenance {
                        entity_id: GIANT_MAUL.into(),
                        mod_tags: Some("".into()),
                        ..Default::default()
                    },
                    ..common::item_pkt(
                        "ui_slot:weapon1_rune",
                        SlotKind::WeaponMain,
                        &[("local_spirit", displayed_val, true)],
                    )
                },
            ],
            ..Default::default()
        };
        common::assert_pack_values(&pack, web_maul, [(Spirit, 30.)]);
    }

    // 5. Weapon socketed with Idol of the Martyr (`25% reduced Spirit`), unscaled (-25%) and scaled (-50%).
    let martyr_raw = "Rarity: RARE\nMartyr Maul\nGiant Maul\nSockets: S\nRune: Idol of the Martyr\nImplicits: 2\n{enchant}{rune}Meta Skills gain 40% increased Energy\n{enchant}{rune}25% reduced Spirit\n+10 to Strength";
    let mut martyr_imp = import_weapon(martyr_raw);
    assert!(martyr_imp.build.import_unsupported.is_empty());
    common::add_stat(&mut martyr_imp.build, "base", "base_spirit", 100.);
    common::assert_pack_values(&pack, martyr_imp.build, [(Spirit, 75.)]);

    let martyr_scaled_raw = "Rarity: RARE\nScaled Martyr Maul\nGiant Maul\nSockets: S\nRune: Idol of the Martyr\nImplicits: 2\n{enchant}{rune}Meta Skills gain 40% increased Energy\n{enchant}{rune}25% reduced Spirit\n100% increased effect of Socketed Augment Items";
    let mut martyr_scaled_imp = import_weapon(martyr_scaled_raw);
    assert!(
        martyr_scaled_imp.build.import_unsupported.is_empty(),
        "{:?}",
        martyr_scaled_imp.build.import_unsupported
    );
    common::add_stat(&mut martyr_scaled_imp.build, "base", "base_spirit", 100.);
    common::assert_pack_values(&pack, martyr_scaled_imp.build, [(Spirit, 50.)]);

    // 6. Fail-closed boundary: native `SourceDomain::Item` on non-sceptre weapon, passive, armour,
    //    and orphan `WeaponMain` clipboard packets without an equipped base all report `unexecuted_mod_key`.
    for stat in ["local_spirit", "local_spirit_+%"] {
        let native_weapon = BuildSpec {
            equipped_bases: vec![(SlotKind::WeaponMain, STRIKING_SPEAR.into())],
            skip_base_implicits: true,
            packets: vec![
                common::entity_item_pkt(
                    "native_spear",
                    SlotKind::WeaponMain,
                    STRIKING_SPEAR,
                    true,
                    &[(stat, 20., true)],
                ),
                common::passive_pkt("base", &[("base_spirit", 100.)]),
            ],
            ..Default::default()
        };
        let r_native = common::eval_pack(&pack, native_weapon, &[Spirit]);
        common::assert_rejected_stat(&r_native, "unexecuted_mod_key", stat);
        common::approx(r_native.metrics[&Spirit], 100.);

        let orphan_weapon = BuildSpec {
            packets: vec![
                SourcePacket {
                    domain: SourceDomain::Clipboard {
                        locale: LocaleCode::En,
                        slot: SlotKind::WeaponMain,
                    },
                    ..common::item_pkt("orphan_w", SlotKind::WeaponMain, &[(stat, 20., true)])
                },
                common::passive_pkt("base", &[("base_spirit", 100.)]),
            ],
            ..Default::default()
        };
        let r_orphan = common::eval_pack(&pack, orphan_weapon, &[Spirit]);
        common::assert_rejected_stat(&r_orphan, "unexecuted_mod_key", stat);
        common::approx(r_orphan.metrics[&Spirit], 100.);

        let passive_bad = BuildSpec {
            packets: vec![
                common::passive_pkt("p_bad", &[(stat, 20.)]),
                common::passive_pkt("base", &[("base_spirit", 100.)]),
            ],
            ..Default::default()
        };
        let r_passive = common::eval_pack(&pack, passive_bad, &[Spirit]);
        common::assert_rejected_stat(&r_passive, "unexecuted_mod_key", stat);
        common::approx(r_passive.metrics[&Spirit], 100.);
    }
}

#[test]
fn winters_bite_legacy_and_native_opening_blow_freeze_lines_decode_locally() {
    use pobr_core::{
        ConditionKey::EnemyFullLife, MetricId::MainHandAvgHit, build_export::encode_pob_xml,
        import_build_code,
    };

    let pack = load_pack();
    let decoder = &*DECODER;
    for line in [
        "Freezes targets with Opening Blows, no more than once per enemy",
        "Freezes targets with Opening Blows",
    ] {
        for slot in [SlotKind::WeaponMain, SlotKind::Unknown] {
            let decoded = decoder.decode_line(line, LocaleCode::En, slot);
            let LineDecode::Resolved(cand) = decoded else {
                panic!("expected resolved candidate for {line:?} on {slot:?}, got {decoded:?}");
            };
            assert!(cand.any_local);
            assert_eq!(
                cand.slots,
                [StatSlot {
                    stat_id: "local_always_freeze_on_opening_strike".into(),
                    value: 1.0,
                    is_local: true,
                }]
            );
        }
    }
    // Packs without the stat do not register the legacy alias.
    let mut stripped = (*pack).clone();
    stripped
        .stats
        .retain(|s| s.id != "local_always_freeze_on_opening_strike");
    stripped.csd.retain(|r| {
        !r.ids
            .iter()
            .any(|id| id == "local_always_freeze_on_opening_strike")
    });
    let empty_dec = ClipboardDecoder::from_pack(&stripped);
    assert_matches!(
        empty_dec.decode_line(
            "Freezes targets with Opening Blows",
            LocaleCode::En,
            SlotKind::WeaponMain
        ),
        LineDecode::Unmatched { .. }
    );

    // Full PoB2 XML import of Winter's Bite (legacy wording) grants Opening Blow guaranteed Freeze.
    let xml = r#"<PathOfBuilding2>
      <Build level="90" className="Witch"/>
      <Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: UNIQUE
Winter's Bite
Glass Shank
Implicits: 0
{tags:elemental,cold,ailment}Freezes targets with Opening Blows
        </Item>
        <ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp = import_build_code(&encode_pob_xml(xml).unwrap(), Some(&pack), Some(decoder)).unwrap();
    assert!(
        imp.build.import_unsupported.is_empty(),
        "{:?}",
        imp.build.import_unsupported
    );
    let mut b = imp.build;
    b.skill_level = Some(common::level_20("MeleeDaggerPlayer"));
    let closed = common::checked(common::eval_pack(&pack, b.clone(), &[MainHandAvgHit]));
    assert!(!closed.skill_use.contains_key("freeze_on_hit_pct"));
    let open = common::checked(common::eval_pack(
        &pack,
        common::with_condition(&b, EnemyFullLife, true),
        &[MainHandAvgHit],
    ));
    common::approx(open.skill_use["freeze_on_hit_pct"], 100.0);
}

#[test]
fn runeseekers_call_legacy_pob_and_web_scaling_and_empty_sockets() {
    use pobr_core::{
        Augments, BuildSpec, ConditionKey, MetricId::*, Provenance, SourceDomain, SourcePacket,
        build_export::encode_pob_xml, import_build_code,
    };

    let pack = load_pack();
    let decoder = &*DECODER;
    const WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWandUnique2VerisiumUnique1";

    let import_slot = |slot_name: &str, raw: &str| {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="90" className="Witch"/><Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree><Items activeItemSet="1"><Item id="1">{raw}</Item><ItemSet id="1"><Slot name="{slot_name}" itemId="1"/></ItemSet></Items></PathOfBuilding2>"#
        );
        import_build_code(&encode_pob_xml(&xml).unwrap(), Some(&pack), Some(decoder)).unwrap()
    };

    // Per-rune truncation gives 5 * floor(18 * 2.65), not floor(90 * 2.65).
    for displayed_fire in [90, 235, 238] {
        let raw = format!(
            r#"Rarity: UNIQUE
Runeseeker's Call
Runemastered Runic Fork
Sockets: S S S S S S
Rune: Legacy of Runeseeker's Call
{}Implicits: 4
{{enchant}}{{rune}}65% increased effect of Socketed Runes
{{enchant}}{{rune}}Gain {displayed_fire}% of Damage as Extra Fire Damage
{{enchant}}{{rune}}Bonded: +265 to maximum Mana
{{enchant}}{{rune}}Bonded: 395% increased Ignite Magnitude
Only Runes can be Socketed in this item
100% increased effect of Socketed Runes"#,
            "Rune: Perfect Desert Rune\n".repeat(5)
        );
        let imp = import_slot("Weapon 1", &raw);
        if displayed_fire == 238 {
            let r = common::eval_pack(&pack, imp.build, &[MaxMana]);
            common::assert_reason(&r, "unverified_socket_grants");
            assert!(
                r.coverage_gate
                    .unsupported
                    .iter()
                    .any(|u| u.stat_id == "local_rune_effect_+%")
            );
            continue;
        }
        assert!(
            imp.build.import_unsupported.is_empty(),
            "{:?}",
            imp.build.import_unsupported
        );
        let fire = imp
            .build
            .packets
            .iter()
            .flat_map(|p| &p.slots)
            .find(|s| s.stat_id == "non_skill_base_all_damage_%_to_gain_as_fire")
            .expect("scaled fire gain slot");
        common::approx(fire.value, 235.);
        let base_r = common::checked(common::eval_pack(&pack, imp.build.clone(), &[MaxMana]));
        let mut rt: BuildSpec =
            serde_json::from_str(&serde_json::to_string(&imp.build).unwrap()).unwrap();
        rt.scenario.conditions.insert(ConditionKey::Bonded);
        let bonded_r = common::checked(common::eval_pack(&pack, rt, &[MaxMana]));
        common::approx(bonded_r.metrics[&MaxMana] - base_r.metrics[&MaxMana], 265.);
    }

    // No explicit item effect. The socket alone grants 65%.
    for spell_dmg in [60., 99.] {
        let mut aug = Augments::default();
        aug.names = vec![
            "Legacy of Runeseeker's Call".into(),
            "Perfect Iron Rune".into(),
        ];
        let mut web = BuildSpec {
            equipped_bases: vec![(SlotKind::WeaponMain, WAND.into())],
            skip_base_implicits: true,
            packets: vec![
                SourcePacket {
                    domain: SourceDomain::Clipboard {
                        locale: LocaleCode::En,
                        slot: SlotKind::WeaponMain,
                    },
                    provenance: Provenance {
                        entity_id: WAND.into(),
                        augments: Some(Box::new(aug)),
                        ..Default::default()
                    },
                    ..common::item_pkt("ui_slot:weapon1", SlotKind::WeaponMain, &[])
                },
                SourcePacket {
                    domain: SourceDomain::Clipboard {
                        locale: LocaleCode::En,
                        slot: SlotKind::WeaponMain,
                    },
                    provenance: Provenance {
                        entity_id: WAND.into(),
                        mod_tags: Some("".into()),
                        ..Default::default()
                    },
                    ..common::item_pkt(
                        "ui_slot:weapon1_rune",
                        SlotKind::WeaponMain,
                        &[
                            ("local_rune_effect_+%", 65., true),
                            ("spell_damage_+%", spell_dmg, false),
                        ],
                    )
                },
            ],
            ..Default::default()
        };
        let base_r = common::checked(common::eval_pack(&pack, web.clone(), &[MaxMana]));
        web.scenario.conditions.insert(ConditionKey::Bonded);
        let bonded_r = common::checked(common::eval_pack(&pack, web, &[MaxMana]));
        common::approx(bonded_r.metrics[&MaxMana] - base_r.metrics[&MaxMana], 165.);
    }

    let empty_belt = "Rarity: UNIQUE\nDarkness Enthroned\nFine Belt\nImplicits: 0\n75% increased effect of Socketed Augment Items\nThis item gains bonuses from Socketed Items as though it was Gloves";
    let belt_imp = import_slot("Belt", empty_belt);
    assert!(belt_imp.build.import_unsupported.is_empty());
    common::checked(common::eval_pack(&pack, belt_imp.build, &[MaxLife]));
}

#[test]
fn maximum_quality_cap_mods_are_no_combat_effect_across_clipboard_pob_and_bases() {
    use pobr_core::{
        BuildSpec, LineDecode, LocaleCode, MetricId::*, SlotKind, build_export::encode_pob_xml,
        import_build_code,
    };

    let pack = load_pack();
    let decoder = &*DECODER;

    // Both unsigned ("20% to Maximum Quality") and signed ("+20% to Maximum Quality")
    // plus the legacy "Maximum Quality is 50%" form decode cleanly to native stats.
    for (line, expected_id, expected_val) in [
        ("20% to Maximum Quality", "local_maximum_quality_+", 20.0),
        ("+20% to Maximum Quality", "local_maximum_quality_+", 20.0),
        ("Maximum Quality is 50%", "local_maximum_quality_is_%", 50.0),
    ] {
        let LineDecode::Resolved(cand) =
            decoder.decode_line(line, LocaleCode::En, SlotKind::Jewellery)
        else {
            panic!("expected {line:?} to resolve via native CSD");
        };
        assert_eq!(cand.slots.len(), 1);
        assert_eq!(cand.slots[0].stat_id, expected_id);
        common::approx(cand.slots[0].value, expected_val);
    }

    // PoB2 XML import with signed, unsigned/fractured, and legacy "Maximum Quality is X%"
    // lines decodes all three via native CSD (not silently skipped) as NoCombatEffect.
    let xml = r#"<PathOfBuilding2>
      <Build level="90" className="Witch"/>
      <Tree activeSpec="1"><Spec treeVersion="0_1" nodes=""/></Tree>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: RARE
Test Ring
Breach Ring
Quality: 30
Implicits: 1
+20% to Maximum Quality
{prefix}{fractured}{custom}20% to Maximum Quality
Maximum Quality is 50%
+50 to maximum Life
        </Item>
        <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
      </Items>
    </PathOfBuilding2>"#;
    let imp = import_build_code(&encode_pob_xml(xml).unwrap(), Some(&pack), Some(decoder)).unwrap();
    assert!(
        imp.build.import_unsupported.is_empty(),
        "{:?}",
        imp.build.import_unsupported
    );
    let rep = common::checked(common::eval_pack(&pack, imp.build, &[MaxLife]));
    assert_eq!(rep.coverage_gate.no_combat_slots, 3);

    // Direct native base evaluation: Breach Ring completes cleanly without unsupported entries,
    // while Greatbow keeps its unmodeled projectile_attack_range_+% penalty honest.
    let mut breach_base = BuildSpec::default();
    breach_base.equipped_bases.push((
        SlotKind::Jewellery,
        "Metadata/Items/Rings/FourRingBreach".into(),
    ));
    let breach_rep = common::checked(common::eval_pack(&pack, breach_base, &[MaxLife]));
    assert_eq!(breach_rep.coverage_gate.no_combat_slots, 1);

    let mut greatbow = BuildSpec::default();
    greatbow.equipped_bases.push((
        SlotKind::WeaponMain,
        "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow12".into(),
    ));
    let greatbow_rep = common::eval_pack(&pack, greatbow, &[MaxLife]);
    assert!(
        !greatbow_rep
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "local_maximum_quality_+"),
        "local_maximum_quality_+ should not fail closed: {:?}",
        greatbow_rep.coverage_gate.unsupported
    );
    assert!(
        greatbow_rep
            .coverage_gate
            .unsupported
            .iter()
            .any(|u| u.stat_id == "projectile_attack_range_+%"),
        "Greatbow range penalty must remain honestly unsupported: {:?}",
        greatbow_rep.coverage_gate.unsupported
    );

    // Both stats record strictly as NoCombatEffect without altering combat metrics.
    let baseline = common::checked(common::eval_pack(&pack, BuildSpec::default(), &[MaxLife]));
    let mut with_caps = BuildSpec::default();
    with_caps.packets.push(common::item_pkt(
        "max_qual_caps",
        SlotKind::Jewellery,
        &[
            ("local_maximum_quality_+", 20.0, true),
            ("local_maximum_quality_is_%", 40.0, true),
        ],
    ));
    let capped = common::checked(common::eval_pack(&pack, with_caps, &[MaxLife]));
    common::approx(capped.metrics[&MaxLife], baseline.metrics[&MaxLife]);
    assert_eq!(
        capped.coverage_gate.no_combat_slots,
        baseline.coverage_gate.no_combat_slots + 2
    );
}

#[test]
fn track1_clipboard_spectre_companion_prism_abyssal_undying_hate_and_onslaught() {
    use pobr_core::{
        BuildSpec, LineDecode, LocaleCode, MetricId::*, SlotKind, build_export::encode_pob_xml,
        import_build_code,
    };

    let pack = load_pack();
    let decoder = &*DECODER;

    // 1. Prism of Belief `+N to Level of all Spectre / Companion Skills` (bare name without `: {0}`).
    for (line, expected_id, expected_lv) in [
        (
            "+2 to Level of all Spectre Skills",
            "Metadata/Items/Gems/SkillGemSummonSpectre",
            2.0,
        ),
        (
            "+1 to Level of all Companion Skills",
            "Metadata/Items/Gems/SkillGemSummonBeast",
            1.0,
        ),
    ] {
        let LineDecode::Resolved(c) = decoder.decode_line(line, LocaleCode::En, SlotKind::Jewel)
        else {
            panic!("expected {line} to resolve");
        };
        assert_eq!(
            c.slots[0].stat_id,
            "unique_jewel_specific_skill_level_+_level"
        );
        common::approx(c.slots[0].value, expected_lv);
        assert_eq!(pack.specific_gems[&(c.slots[1].value as u16)], expected_id);
    }

    // 2. Headhunter string-parameterized corruption line in English + Forged by Passion of Aldur.
    let LineDecode::Resolved(hh_en) = decoder.decode_line(
        "When stealing Fire Resistance, instead gain a random Shrine buff for 20 seconds",
        LocaleCode::En,
        SlotKind::Jewellery,
    ) else {
        panic!("expected EN Headhunter corruption line to resolve");
    };
    assert_eq!(
        hh_en.slots[0].stat_id,
        "headhunter_corruption_mod_index_X_into_random_shrine_mod"
    );
    common::approx(hh_en.slots[0].value, 1.0);

    let LineDecode::Resolved(forged_en) = decoder.decode_line(
        "Forged by Passion of Aldur",
        LocaleCode::En,
        SlotKind::WeaponMain,
    ) else {
        panic!("expected EN Forged by Passion of Aldur to resolve");
    };
    assert_eq!(
        forged_en.slots[0].stat_id,
        "dummy_display_stat_rune_fire_convert"
    );

    // 3. Split PoB2-sorted `Undying Hate` (Ulaman/Tecrod sorting after `{tags:red_herring}Historic`)
    //    + `One Conquered Notable Passive Skill becomes Kingslayer`, plus `Thrillsteel` `Onslaught`
    //    and `Loreweave` item-rarity-only modifier.
    let socket_gid = pack.jewel_slots[0].1;
    let xml = format!(
        r#"<PathOfBuilding2>
      <Build level="90" className="Witch"/>
      <Tree activeSpec="1">
        <Spec treeVersion="0_1" nodes="{socket_gid}">
          <Sockets><Socket nodeId="{socket_gid}" itemId="1"/></Sockets>
        </Spec>
      </Tree>
      <Items activeItemSet="1">
        <Item id="1">
Rarity: UNIQUE
Undying Hate
Timeless Jewel
Radius: Very Large
Implicits: 0
Passives in radius are Conquered by the Abyssals
Desecration makes this item unstable
{{tags:red_herring}}Historic
{{tags:red_herring}}Glorifying the defilement of 24549 souls in tribute to Ulaman
{{desecrated}}One Conquered Notable Passive Skill becomes Kingslayer
        </Item>
        <Item id="2">
Rarity: UNIQUE
Thrillsteel
Spired Greathelm
Armour: 200
Implicits: 0
Onslaught
        </Item>
        <Item id="3">
Rarity: UNIQUE
Loreweave
Full Plate
Armour: 300
Implicits: 0
99% reduced Rarity of Items found
Your other Modifiers to Rarity of Items found do not apply
        </Item>
        <ItemSet id="1">
          <Slot name="Helmet" itemId="2"/>
          <Slot name="Body Armour" itemId="3"/>
        </ItemSet>
      </Items>
    </PathOfBuilding2>"#
    );
    let imp =
        import_build_code(&encode_pob_xml(&xml).unwrap(), Some(&pack), Some(decoder)).unwrap();
    assert_eq!(imp.summary.unmatched_item_lines, 0);
    assert!(
        imp.build.import_unsupported.is_empty(),
        "{:?}",
        imp.build.import_unsupported
    );
    let mut b = imp.build;
    b.skill_level = Some(common::level_20("ArcPlayer"));
    let rep = common::eval_pack(&pack, b, &[MainHandAps]);
    assert!(
        rep.coverage_gate.unsupported.is_empty(),
        "{:?}",
        rep.coverage_gate.unsupported
    );
    assert!(
        rep.coverage_gate
            .excluded
            .iter()
            .all(|e| e.reason == "unmodeled_alternate_tree")
            && rep.coverage_gate.excluded.len() >= 4,
        "expected alternate-tree exclusions, got: {:?}",
        rep.coverage_gate.excluded
    );
    let no_onslaught = BuildSpec {
        skill_level: Some(common::level_20("ArcPlayer")),
        ..Default::default()
    };
    let base_cast = common::checked(common::eval_pack(&pack, no_onslaught, &[MainHandAps])).metrics
        [&MainHandAps];
    // Thrillsteel's permanent Onslaught increases CastRate by +20%.
    common::approx(rep.metrics[&MainHandAps], base_cast * 1.2);

    // `Onslaught` stays fail-closed (`Ambiguous`) when slot is Unknown or Flask.
    for slot in [SlotKind::Unknown, SlotKind::Flask] {
        assert!(matches!(
            decoder.decode_line("Onslaught", LocaleCode::En, slot),
            LineDecode::Ambiguous { .. }
        ));
    }
}
