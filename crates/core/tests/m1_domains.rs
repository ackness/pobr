use std::collections::BTreeSet;
use std::env;
use std::fs;

use pobr_core::{
    BuildSpec, ClipboardDecoder, GamePack, LineDecode, LocaleCode, LocalePack, MetricId, Session,
    SlotKind,
};

pub mod common;

fn load_pack() -> std::sync::Arc<GamePack> {
    common::load_pack().expect("POBR_NEXT_PACK")
}

fn locale(id: &str) -> LocalePack {
    let path = env::var(id).expect(id);
    LocalePack::from_json_slice(&fs::read(path).expect(id)).expect(id)
}

#[test]
fn pack_lookups_are_independent_of_input_order() {
    let mut pack = (*load_pack()).clone();
    let node = pack.passives[0].clone();
    let item = pack.base_items[0].clone();
    let modifier = pack.mods[0].clone();
    let skill = pack
        .skill_sets
        .iter()
        .find(|s| s.is_primary)
        .unwrap()
        .clone();
    let level = pack.skill_levels[0].clone();
    pack.skill_levels.reverse();
    pack.passives.reverse();
    pack.base_items.reverse();
    pack.mods.reverse();
    pack.skill_sets.reverse();
    pack.sort_for_lookup();
    assert_eq!(
        pack.find_skill_level(&level.effect_id, level.set_index, level.level),
        Some(&level)
    );
    assert_eq!(pack.passive(node.graph_id), Some(&node));
    assert_eq!(pack.base_item(&item.id), Some(&item));
    assert_eq!(pack.item_mod(&modifier.id), Some(&modifier));
    assert_eq!(pack.primary_skill_set(&skill.effect_id), Some(&skill));
    assert!(pack.skill_set("nonexistent-effect", 0).is_none());
    assert!(pack.skill_set(&skill.effect_id, u8::MAX).is_none());
}

#[test]
fn m1_full_domains_and_referential_integrity() {
    let pack = load_pack();
    assert_eq!(pack.meta.schema_version, 18);
    for (id, colour) in [
        ("SupportAddedFireDamagePlayer", 1),
        ("SupportAddedLightningDamagePlayer", 2),
        ("SupportAddedChaosDamagePlayer", 3),
        ("SupportArbitersCallingPlayer", 4),
    ] {
        assert_eq!(pack.primary_skill_set(id).unwrap().support_colour, colour);
    }
    assert_eq!(pack.constants, Default::default());
    assert_eq!(pack.jewel_radii["Medium"], [966, 924, 1176]);
    for (id, cap) in [
        ("SupportCombustionPlayer", 40),
        ("ChaosFrogExplosionPlayer", 40),
        ("SupportAddedChaosDamagePlayer", 0),
        ("TriggeredManaFlarePlayer", 0),
    ] {
        assert_eq!(pack.primary_skill_set(id).unwrap().socket_level_cap, cap);
    }
    assert_eq!(pack.meta.realm, "international");

    // GamePack CSD must contain ONLY canonical English (lang = None).
    assert!(!pack.csd.is_empty());
    assert!(
        pack.csd.iter().all(|c| c.lang.is_none()),
        "GamePack.csd must not carry non-English translations"
    );

    // Passive tree graph: >5000 nodes, all connections closed.
    assert!(pack.passives.len() > 5_000);
    let graph_ids: BTreeSet<u32> = pack.passives.iter().map(|n| n.graph_id).collect();
    assert_eq!(graph_ids.len(), pack.passives.len());
    for node in &pack.passives {
        for &target in &node.connections {
            assert!(graph_ids.contains(&target), "dangling edge -> {target}");
        }
    }

    // Base items: 100% of implicit_mods resolve to compiled pack.mods.
    assert!(pack.base_items.len() > 5_000);
    let mod_ids: BTreeSet<&str> = pack.mods.iter().map(|m| m.id.as_str()).collect();
    let mut implicit_refs = 0usize;
    for b in &pack.base_items {
        for m in &b.implicit_mods {
            implicit_refs += 1;
            assert!(mod_ids.contains(m.as_str()), "dangling implicit mod {m}");
        }
    }
    assert!(implicit_refs > 900, "expected >900 resolved implicit refs");

    // Primary StatSet join regression checks (VolatileDeadPlayer L1 & CrushingFearPlayer L1).
    let vd = pack
        .find_skill_level("VolatileDeadPlayer", 0, 1)
        .expect("VolatileDeadPlayer level 1");
    assert_eq!(vd.spell_crit_chance, Some(700));

    let cf = pack
        .find_skill_level("CrushingFearPlayer", 0, 1)
        .expect("CrushingFearPlayer level 1");
    assert_eq!(cf.base_multiplier, Some(1000));

    // v3 checks: quality stats, multi-StatSet levels, support type filters, monsters & minion scaling.
    assert!(
        pack.skill_sets.iter().any(|s| !s.quality_stats.is_empty()),
        "expected v3 quality_stats"
    );
    assert!(
        pack.skill_levels.iter().any(|s| s.set_index > 0),
        "expected v3 additional stat-set skill_levels"
    );
    assert!(
        pack.skill_sets
            .iter()
            .any(|s| s.is_support && !s.allowed_skill_types.is_empty()),
        "expected v3 support allowed_skill_types"
    );
    assert_eq!(pack.monster_levels.len(), 100);
    assert_eq!(pack.monster_level(82).unwrap().leech_resistance, [9316; 2]);
    assert_eq!(pack.constants.effective_max_damage_for_leech, 40000.);
    assert!(pack.monster_levels[81].ally_life > 0);
    assert!(pack.monster_levels[81].minion_damage > 0.0);
    assert!(pack.monster_varieties.len() > 1_000);
    assert!(
        pack.monster_varieties
            .iter()
            .any(|m| !m.base_damage_ignores_attack_speed)
    );
    assert!(pack.minion_level_scaling.len() >= 30);
}

#[test]
fn m1_locale_pack_decoupled_from_calc_and_drives_decoding() {
    let pack = load_pack();
    let [en, tw, cn] = [
        "POBR_NEXT_LOCALE_EN",
        "POBR_NEXT_LOCALE_TW",
        "POBR_NEXT_LOCALE_CN",
    ]
    .map(locale);

    // Honest realm metadata: international facts must never be mislabeled as china.
    for locale in [&en, &tw, &cn] {
        assert_eq!(locale.meta.schema_version, 2);
        assert_eq!(locale.meta.realm, "international");
        locale.validate_against(&pack).expect("locale matches pack");
    }

    // Mismatched locale pack is rejected.
    let mut bad = tw.clone();
    bad.meta.game_patch = "0.0.0".into();
    assert!(bad.validate_against(&pack).is_err());

    // Without LocalePacks, GamePack decodes English but NOT Traditional Chinese.
    let en_only = ClipboardDecoder::from_pack(&pack);
    let en_res = en_only
        .decode_block(
            "20% increased Attack Speed",
            LocaleCode::En,
            SlotKind::WeaponMain,
        )
        .expect("en decode");
    let LineDecode::Resolved(en_cand) = &en_res[0] else {
        panic!("expected English line to resolve, got {:?}", en_res[0]);
    };
    let tw_without_loc = en_only
        .decode_block("增加20%攻擊速度", LocaleCode::ZhTw, SlotKind::WeaponMain)
        .expect("tw decode without locale");
    assert!(
        matches!(tw_without_loc[0], LineDecode::Unmatched { .. }),
        "without LocalePack, zh-TW must not match"
    );

    // With LocalePacks attached, zh-TW/zh-CN decoding is driven by LocalePack.
    let with_loc = ClipboardDecoder::from_pack_with_locales(&pack, &[&tw, &cn]).expect("locales");
    let tw_res = with_loc
        .decode_block("增加20%攻擊速度", LocaleCode::ZhTw, SlotKind::WeaponMain)
        .expect("tw decode");
    let LineDecode::Resolved(tw_cand) = &tw_res[0] else {
        panic!(
            "expected zh-TW line to resolve with LocalePack, got {:?}",
            tw_res[0]
        );
    };
    assert_eq!(en_cand.slots[0].stat_id, tw_cand.slots[0].stat_id);
    assert_eq!(en_cand.slots[0].value, tw_cand.slots[0].value);

    // Native jewel selectors follow the gem across edits and locales.
    let read = |text, loc| match with_loc.decode_line(text, loc, SlotKind::Jewel) {
        LineDecode::Resolved(c) => c.slots,
        other => panic!("{other:?}"),
    };
    let mut jewel = common::item_pkt("prism", SlotKind::Jewel, &[]);
    jewel.slots = read("+2 to Level of all Spark Skills", LocaleCode::En);
    assert_eq!(jewel.slots, read("所有电球技能等级 +2", LocaleCode::ZhCn));
    assert_eq!(jewel.slots, read("全部電球技能+2等級", LocaleCode::ZhTw));
    let metric = MetricId::MainHandAvgHit;
    let eval = |id, n, packets| {
        let b = BuildSpec {
            skill_level: Some((String::from(id), n)),
            packets,
            ..Default::default()
        };
        common::eval_pack(&pack, b, &[metric])
    };
    for (id, level) in [("SparkPlayer", 3), ("ArcPlayer", 1)] {
        let r = eval(id, 1, vec![jewel.clone()]);
        assert!(r.metrics[&metric] > 0.);
        assert_eq!(r.metrics, eval(id, level, vec![]).metrics);
    }
    jewel.slots.pop();
    common::assert_reason(&eval("SparkPlayer", 1, vec![jewel]), "unmapped_stat_id");

    // Core calculation never takes or requires a LocalePack.
    let session = Session::open(BuildSpec::default()).expect("open session");
    let r1 = session.eval(&[MetricId::CombinedDps]);
    let r2 = session.eval(&[MetricId::CombinedDps]);
    assert_eq!(r1, r2);
    assert!(r1.complete);
}

#[test]
fn planner_v1_ids_hints_and_invalid_files() {
    use pobr_core::{BuildDocument, export_planner_file, import_planner_file};
    use serde_json::json;
    let pack = load_pack();
    let en = locale("POBR_NEXT_LOCALE_EN");
    let source = json!({
        "name":"Test","author":"A","link":"https://example.org","description":"笔记","ascendancy":"Witch1",
        "passives":["lightning14",{"id":"duelist_class_start14_","weapon_set":2,"additional_text":"Attribute: dex","level_interval":[2,9]}],
        "skills":[{"id":"Metadata/Items/Gems/SkillGemFireball","additional_text":"Level 18, 12% Quality","level_interval":[2,18],
                    "support_skills":[{"id":"Metadata/Items/Gem/SupportGemAcrimony","additional_text":"Level 2"}]},
                  "Metadata/Items/Gems/SkillGemHeraldOfAsh"],
        "inventory_slots":[{"inventory_id":"Helm1","additional_text":"A suggestion","level_interval":4}]
    });
    let import = |s: &str| import_planner_file(s, &pack, Some(&en));
    let first = import(&source.to_string()).unwrap();
    let b = &first.imported.build;
    assert_eq!(
        (
            b.level,
            b.class_name.as_str(),
            first.meta.ascendancy_name.as_str()
        ),
        (1, "Witch", "Infernalist")
    );
    assert_eq!(b.allocated_passives, [4]);
    assert_eq!(first.meta.weapon_set_nodes[1], [9]);
    assert_eq!(b.passive_attribute_choices, [(9, "dex".into())]);
    assert_eq!(b.skill_level, Some(("FireballPlayer".into(), 18)));
    assert_eq!(b.skill_quality, 12);
    assert_eq!(
        b.linked_support_levels,
        [("SupportAcrimonyPlayer".into(), 2)]
    );
    assert_eq!(b.active_buffs, [("HeraldOfAshPlayer".into(), 1)]);
    assert!(b.equipped_bases.is_empty());
    let out = export_planner_file(
        BuildDocument {
            build: b.clone(),
            meta: first.meta,
        },
        &pack,
        Some(&en),
    )
    .unwrap();
    assert!(out.warnings.is_empty());
    let data: serde_json::Value = serde_json::from_str(&out.json).unwrap();
    for k in ["name", "author", "link", "description", "ascendancy"] {
        assert_eq!(data[k], source[k]);
    }
    assert_eq!(
        data["inventory_slots"][0]["additional_text"],
        "A suggestion"
    );
    assert_eq!(data["passives"][1]["level_interval"], json!([2, 9]));
    assert_eq!(data["skills"][0]["level_interval"], json!([2, 18]));
    assert_eq!(import(&out.json).unwrap().imported, first.imported);
    let mut variant = source.clone();
    variant["passives"] =
        json!([{"id":"spell_and_minion_damage1","weapon_set":0,"level_interval":[2,9]}]);
    let v = import(&variant.to_string()).unwrap();
    assert_eq!(v.imported.build.allocated_passives, [4739]);
    let saved = export_planner_file(
        BuildDocument {
            build: v.imported.build,
            meta: v.meta,
        },
        &pack,
        Some(&en),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&saved.json).unwrap()["passives"],
        variant["passives"]
    );

    let mut swapped = source.clone();
    swapped["skills"][0]["weapon_set"] = json!(2);
    swapped["skills"].as_array_mut().unwrap().truncate(1);
    let mut second = import(&swapped.to_string()).unwrap();
    assert_eq!(second.meta.active_weapon_set, 2);
    assert_eq!(second.imported.build.allocated_passives, [4, 9]);
    second.imported.build.passive_variant_overrides.push((9, 2));
    second.meta.items.extend([
        ("Weapon 1 Swap".into(), "Rarity: NORMAL\nBone Wand".into()),
        ("Jewel 344".into(), "Ruby".into()),
    ]);
    let saved = export_planner_file(
        BuildDocument {
            build: second.imported.build,
            meta: second.meta,
        },
        &pack,
        Some(&en),
    )
    .unwrap();
    assert_eq!(saved.warnings.len(), 2);
    let data: serde_json::Value = serde_json::from_str(&saved.json).unwrap();
    assert_eq!(data["inventory_slots"][1]["inventory_id"], "Weapon2");
    assert!(
        import(&saved.json)
            .unwrap()
            .imported
            .build
            .equipped_bases
            .is_empty()
    );
    assert!(import(r#"{"name":"Empty","passives":[],"skills":[],"inventory_slots":[]}"#).is_ok());
    for bad in [
        "{",
        "[]",
        "{}",
        r#"{"name":"Only"}"#,
        r#"{"name":"a","name":"b","skills":[],"passives":[]}"#,
    ] {
        assert!(import(bad).is_err());
    }
    for (key, value) in [
        ("items", json!([])),
        ("format", json!("unknown")),
        ("passives", json!(null)),
        ("skills", json!({})),
        ("inventory_slots", json!([{}])),
        ("passives", json!([{"id":"lightning14","weapon_set":4}])),
        (
            "passives",
            json!(["lightning14",{"id":"lightning14","weapon_set":2}]),
        ),
        ("skills", json!([{"id":"bad","level_interval":[10,2]}])),
        ("skills", json!(["UnknownGem"])),
        ("ascendancy", json!("Unknown")),
    ] {
        let mut bad = source.clone();
        bad[key] = value;
        assert!(import(&bad.to_string()).is_err(), "accepted {key}");
    }
}

#[test]
fn shared_store_pins_sessions_and_replaces_locale_templates_atomically() {
    let mut store = pobr_core::SessionStore::default();
    let pack = fs::read(env::var("POBR_NEXT_PACK").unwrap()).unwrap();
    let tw = fs::read(env::var("POBR_NEXT_LOCALE_TW").unwrap()).unwrap();
    assert!(store.load_locale(&tw).is_err());
    store.load_pack(&pack).unwrap();
    let id = store.open(BuildSpec::default()).unwrap();
    let original = store.get(id).unwrap().pack().unwrap().clone();
    store.load_locale(&tw).unwrap();
    let decode = |store: &pobr_core::SessionStore| {
        store.decoder().unwrap().decode_line(
            "增加20%攻擊速度",
            LocaleCode::ZhTw,
            SlotKind::WeaponMain,
        )
    };
    let mut replacement = LocalePack::from_json_slice(&tw).unwrap();
    replacement.csd.clear();
    let valid = serde_json::to_vec(&replacement).unwrap();
    replacement.meta.game_patch = "mismatch".into();
    assert!(
        store
            .load_locale(&serde_json::to_vec(&replacement).unwrap())
            .is_err()
    );
    assert!(matches!(decode(&store), LineDecode::Resolved(_)));
    store.load_locale(&valid).unwrap();
    assert!(matches!(decode(&store), LineDecode::Unmatched { .. }));
    store.load_pack(&pack).unwrap();
    assert!(store.locale("zh-TW").is_none());
    assert!(std::sync::Arc::ptr_eq(
        &original,
        store.get(id).unwrap().pack().unwrap()
    ));
    assert!(!std::ptr::eq(original.as_ref(), store.pack().unwrap()));
    assert!(store.close(id));
    assert!(store.get(id).is_err());
    assert!(!store.close(id));
}
