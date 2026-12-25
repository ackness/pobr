use std::collections::BTreeSet;
use std::env;
use std::fs;

use pobr_core::{
    BuildSpec, ClipboardDecoder, GamePack, LineDecode, LocaleCode, LocalePack, MetricId, Session,
    SlotKind,
};

fn load_pack() -> GamePack {
    let path = env::var("POBR_NEXT_PACK")
        .expect("POBR_NEXT_PACK must point to compiled game-pack-1.0.0.5.3.json");
    let bytes = fs::read(&path).expect("read compiled game-pack");
    GamePack::from_json_slice(&bytes).expect("parse GamePack v2")
}

#[test]
fn m1_full_domains_and_referential_integrity() {
    let pack = load_pack();
    assert_eq!(pack.meta.schema_version, 3);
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
    assert!(pack.monster_levels[81].ally_life > 0);
    assert!(pack.monster_levels[81].minion_damage > 0.0);
    assert!(pack.monster_varieties.len() > 1_000);
    assert!(pack.minion_level_scaling.len() >= 30);
}

#[test]
fn m1_locale_pack_decoupled_from_calc_and_drives_decoding() {
    let pack = load_pack();
    let en = LocalePack::from_json_slice(
        &fs::read(env::var("POBR_NEXT_LOCALE_EN").expect("POBR_NEXT_LOCALE_EN")).expect("read en"),
    )
    .expect("parse en");
    let tw = LocalePack::from_json_slice(
        &fs::read(env::var("POBR_NEXT_LOCALE_TW").expect("POBR_NEXT_LOCALE_TW")).expect("read tw"),
    )
    .expect("parse tw");
    let cn = LocalePack::from_json_slice(
        &fs::read(env::var("POBR_NEXT_LOCALE_CN").expect("POBR_NEXT_LOCALE_CN")).expect("read cn"),
    )
    .expect("parse cn");

    // Honest realm metadata: international facts must never be mislabeled as china.
    assert_eq!(en.meta.realm, "international");
    assert_eq!(tw.meta.realm, "international");
    assert_eq!(cn.meta.realm, "international");
    en.validate_against(&pack).expect("en matches pack");
    tw.validate_against(&pack).expect("tw matches pack");
    cn.validate_against(&pack).expect("cn matches pack");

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

    // Core calculation never takes or requires a LocalePack.
    let session = Session::open(BuildSpec::default()).expect("open session");
    let r1 = session.eval(&[MetricId::CombinedDps]);
    let r2 = session.eval(&[MetricId::CombinedDps]);
    assert_eq!(r1, r2);
    assert!(r1.complete);
}
