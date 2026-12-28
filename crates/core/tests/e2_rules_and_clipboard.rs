use std::assert_matches;
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::PathBuf;

use pobr_core::{
    ClipboardDecoder, GamePack, LineDecode, LocaleCode, Provenance, SlotKind, SourceDomain,
    SourceInstanceId, SourcePacket, StatSlot, build_default_registry, decode_build_code,
};

fn load_compiled_pack() -> GamePack {
    let path = env::var_os("POBR_NEXT_PACK")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../../../../../.local/cache/game-pack-1.0.0.5.3.json"));
    let bytes = fs::read(&path).unwrap_or_else(|e| {
        panic!("required compiled game-pack missing (set POBR_NEXT_PACK): {e}")
    });
    GamePack::from_json_slice(&bytes).expect("valid compiled game-pack")
}

#[test]
fn e2_registry_builds_without_duplicates_and_catches_partial_unknowns() {
    let reg = build_default_registry().expect("binding registry compiles cleanly");
    assert!(reg.single_count() >= 450);
    assert!(reg.multi_count() >= 20);

    // Partial parse honesty: 1 known + 1 unknown slot MUST surface in CoverageGate.
    let pkt = SourcePacket {
        instance_id: SourceInstanceId("ring1".into()),
        domain: SourceDomain::Item {
            slot: SlotKind::Jewellery,
            is_local_section: false,
        },
        slots: vec![
            StatSlot {
                stat_id: "base_maximum_life".into(),
                value: 80.0,
                is_local: false,
            },
            StatSlot {
                stat_id: "unknown_future_stat_xyz".into(),
                value: 15.0,
                is_local: false,
            },
        ],
        provenance: Provenance::default(),
    };
    let (effects, gate) = reg.bind_packet(&pkt);
    assert_eq!(effects.len(), 1);
    assert_eq!(gate.modeled_slots, 1);
    assert!(!gate.is_complete());
    assert_eq!(gate.unsupported.len(), 1);
    assert_eq!(gate.unsupported[0].stat_id, "unknown_future_stat_xyz");
}

#[test]
fn e2_domain1_item_subset_meets_95pct_real_coverage_and_csd_disambiguates() {
    let pack = load_compiled_pack();
    let reg = build_default_registry().expect("binding registry");

    // 1. Measure strict coverage across ALL 2,703 rows / 555 distinct ordered stat combos.
    // Separate S0 (audited no-combat) from combat denominator so S0 NEVER inflates coverage.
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
        let pkt = SourcePacket {
            instance_id: SourceInstanceId(m.id.clone()),
            domain: SourceDomain::Item {
                slot: SlotKind::Unknown,
                is_local_section: false,
            },
            slots: m
                .stats
                .iter()
                .map(|s| StatSlot {
                    stat_id: s.stat_id.clone(),
                    value: f64::from(s.max),
                    is_local: s.is_local,
                })
                .collect(),
            provenance: Provenance::default(),
        };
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
    let _ = eligible_rows;

    // 2. Verify Codex's exact CSD counterexample: "10% increased Attack Speed".
    let decoder = ClipboardDecoder::from_pack(&pack);
    let unknown = decoder.decode_line(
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
        ("Gain a Power Charge every 3 seconds while Sprinting", Jewellery, "gain_a_power_charge_every_x_ms_while_sprinting", 3000.),
        ("-1 second to base Energy Shield Recharge delay", Jewellery, "energy_shield_recharge_starts_X_ms_sooner", 1000.),
        ("Flasks gain 0.62 charges per Second", Jewellery, "generate_x_charges_for_any_flask_per_minute", 37.),
    ];
    for (line, slot, stat, raw) in cases {
        let LineDecode::Resolved(c) = decoder.decode_line(line, LocaleCode::En, slot) else {
            panic!("expected unique match for {line}");
        };
        assert_eq!(c.stat_ids, [stat]);
        assert_eq!(c.any_local, slot == WeaponMain);
        assert_eq!(c.slots[0].value, raw);
    }
    let line = "Hitting a Bleeding target Ruptures 1 second of Bleeding, reduced by 25% while dual wielding";
    let LineDecode::Resolved(c) = decoder.decode_line(line, LocaleCode::En, Jewellery) else {
        panic!("expected two independently scaled stats");
    };
    assert_eq!(
        c.slots.iter().map(|s| s.value).collect::<Vec<_>>(),
        [1000., -25.]
    );
}

#[test]
fn multiline_mods_use_complete_native_branches_and_keep_the_next_roll() {
    let decoder = ClipboardDecoder::from_pack(&load_compiled_pack());
    let read = |s: &str| {
        decoder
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
            let item = SourcePacket {
                instance_id: SourceInstanceId("historic".into()),
                domain: SourceDomain::Item {
                    slot: SlotKind::Jewel,
                    is_local_section: false,
                },
                slots: first.slots.clone(),
                provenance: Provenance::default(),
            };
            let registry = build_default_registry().unwrap();
            let (_, gate) = registry.bind_packet(&item);
            assert!(!gate.is_complete());
            assert!(
                gate.unsupported
                    .iter()
                    .all(|u| u.reason == "unmodeled_alternate_tree")
            );
        }
    }
    let pair = "Allies in your Presence gain 25% of the total Armour on your equipped Armour Items\n\
        Allies in your Presence gain 25% of the total Evasion on your equipped Armour Items";
    assert_matches!(read(pair).as_slice(), [LineDecode::Resolved(c)] if c.slots.len() == 1 && c.slots[0].value == 25.);
    for split in [
        pair.replace('\n', "\n--------\n"),
        pair.replace('\n', "\n\n"),
        pair.replace("25% of the total Evasion", "33% of the total Evasion"),
    ] {
        assert_matches!(
            read(&split).as_slice(),
            [LineDecode::Unmatched { .. }, LineDecode::Unmatched { .. }]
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
