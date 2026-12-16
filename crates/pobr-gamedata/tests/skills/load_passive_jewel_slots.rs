use std::collections::BTreeSet;

use pobr_gamedata::{GameData, data_version, repo_data_root};

#[test]
fn curated_jewel_slot_rows_load_and_name_tree_sockets() {
    let game = GameData::new(repo_data_root().join(data_version()));
    let slots = game.passive_jewel_slots().unwrap();
    // Projected directly from target PassiveJewelSlots: contiguous physical rows 0..N
    // (31 rows in 0.5.5, 68 rows in 1.0). A WeGame share's `PassiveJewel_<n>` is row n.
    assert!(
        slots.slots.len() >= 31,
        "expected at least 31 jewel slots, got {}",
        slots.slots.len()
    );
    let mut seen_ids = BTreeSet::new();
    for (expected_idx, slot) in slots.slots.iter().enumerate() {
        assert_eq!(slot.index as usize, expected_idx, "contiguous row index");
        assert!(
            seen_ids.insert(slot.passive_id.as_str()),
            "duplicate passive_id {}",
            slot.passive_id
        );
    }
    assert_eq!(
        slots.passive_id_for_wegame_socket("PassiveJewel_4"),
        Some("jewel_slot1960")
    );
    assert_eq!(
        slots.passive_id_for_wegame_socket("PassiveJewel_5"),
        Some("jewel_slot1961")
    );
    assert_eq!(
        slots.passive_id_for_wegame_socket("PassiveJewel_12"),
        Some("jewel_slot1970")
    );
    assert_eq!(
        slots.passive_id_for_wegame_socket("PassiveJewel_17"),
        Some("jewel_slot1976")
    );
    // 1.0 PassiveJewelSlots extends beyond the 0.5.5 31-row snapshot (row 31 is jewel_slot1983).
    assert_eq!(
        slots.passive_id_for_wegame_socket("PassiveJewel_31"),
        Some("jewel_slot1983")
    );
    // Not a slot name, or a row past the table end.
    assert_eq!(slots.passive_id_for_wegame_socket("jewel_slot1960"), None);
    let past_end = format!("PassiveJewel_{}", slots.slots.len());
    assert_eq!(slots.passive_id_for_wegame_socket(&past_end), None);
    assert_eq!(slots.passive_id_for_wegame_socket("PassiveJewel_x"), None);
    // Every socket that the tree has is named once, and graph IDs match the passive tree.
    let tree = game.passive_nodes().unwrap();
    for slot in slots
        .slots
        .iter()
        .filter(|slot| tree.iter().any(|node| node.id == slot.passive_id))
    {
        let node = tree.iter().find(|node| node.id == slot.passive_id).unwrap();
        assert_eq!(
            node.skill, slot.passive_skill_graph_id,
            "{}",
            slot.passive_id
        );
    }
}
