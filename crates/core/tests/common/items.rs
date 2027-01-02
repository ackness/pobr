//! Web clipboard packets and imported build round-trips used across item tests.
use super::{
    BuildSpec, GamePack, MetricId::ColdRes, SlotKind, SourceDomain, SourcePacket, approx,
    assert_reason, entity_item_pkt, eval_pack,
};
use pobr_core::Augments;
use std::sync::Arc;

#[track_caller]
pub fn json_roundtrip(build: &BuildSpec) -> BuildSpec {
    serde_json::from_str(&serde_json::to_string(build).unwrap()).unwrap()
}

pub fn clipboard_item(
    id: &str,
    slot: SlotKind,
    base: &str,
    stats: &[(&str, f64, bool)],
) -> SourcePacket {
    SourcePacket {
        domain: SourceDomain::Clipboard {
            locale: pobr_core::LocaleCode::En,
            slot,
        },
        ..entity_item_pkt(id, slot, base, false, stats)
    }
}

pub fn socketed_item(
    id: &str,
    slot: SlotKind,
    base: &str,
    augments: Augments,
    stats: &[(&str, f64, bool)],
    runes: &[(&str, f64, bool)],
) -> BuildSpec {
    let mut item = clipboard_item(id, slot, base, stats);
    item.provenance.augments = Some(Box::new(augments));
    let mut build = BuildSpec {
        equipped_bases: vec![(slot, base.into())],
        skip_base_implicits: true,
        packets: vec![item],
        ..Default::default()
    };
    if !runes.is_empty() {
        let mut rune = clipboard_item(&format!("{id}_rune"), slot, base, runes);
        rune.provenance.mod_tags = Some("".into());
        build.packets.push(rune);
    }
    build
}

#[track_caller]
pub fn assert_duplicate_idols(pack: &Arc<GamePack>, mut build: BuildSpec) {
    let mut item = clipboard_item(
        "ui_slot:bodyarmour",
        SlotKind::Armour,
        "Metadata/Items/Armours/BodyArmours/FourBodyInt3Endgame",
        &[],
    );
    item.provenance.mod_tags = Some("".into());
    item.provenance.augments = Some(
        serde_json::from_str(r#"{"names":["Fox Idol","Hawk Idol"],"idol_bonded":true}"#).unwrap(),
    );
    build.packets.push(item);
    let r = eval_pack(pack, build, &[ColdRes]);
    assert_reason(&r, "unverified_socket_grants");
    approx(r.metrics[&ColdRes], -60.);
}
