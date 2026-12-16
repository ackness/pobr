use pobr_data::catalog::PassiveNodeDef;
use pobr_tree::allocation::{Allocation, AllocationTree, EditAction, Grant};
use std::collections::BTreeSet;
fn nodes() -> Vec<PassiveNodeDef> {
    serde_json::from_value(serde_json::json!([
     {"skill":1,"id":"root","kind":"normal","connections":[2]},
     {"skill":2,"id":"travel","kind":"normal","connections":[3,5]},
     {"skill":3,"id":"branch","kind":"normal","connections":[4,6]},
     {"skill":4,"id":"leaf","kind":"notable"},
     {"skill":5,"id":"other","kind":"normal"},
     {"skill":6,"id":"socket","kind":"jewel_socket"},
     {"skill":7,"id":"island","kind":"normal"}
    ]))
    .unwrap()
}
fn tree(nodes: &[PassiveNodeDef]) -> AllocationTree<'_> {
    let mut t = AllocationTree::new(nodes.iter());
    t.roots.insert(1);
    t.class_starts.insert(1);
    t.points_max = 10;
    t.weapon_points_base = 3;
    t
}
fn set(ids: &[u32]) -> BTreeSet<u32> {
    ids.iter().copied().collect()
}
#[test]
fn set_paths_cannot_use_the_other_set_and_shared_promotion_connects() {
    let n = nodes();
    let t = tree(&n);
    let mut a = Allocation {
        shared: set(&[2]),
        exclusive: [set(&[3]), set(&[5])],
        ..Default::default()
    };
    assert_eq!(
        t.edit(&a, 4, 2, EditAction::Allocate).unwrap_err(),
        "no_legal_path"
    );
    let result = t.edit(&a, 4, 1, EditAction::Allocate).unwrap();
    a = result.allocation;
    assert_eq!(a.exclusive[1], set(&[5]));
    assert_eq!(result.points_used, 3);
    let shared = t.edit(&a, 4, 0, EditAction::Promote).unwrap();
    assert_eq!(shared.allocation.shared, set(&[2, 3, 4]));
    assert_eq!(shared.promoted, vec![3, 4]);
    assert_eq!(shared.allocation.exclusive[1], set(&[5]));
}
#[test]
fn shared_refund_previews_both_sets_but_exclusive_refund_keeps_inactive_set() {
    let n = nodes();
    let t = tree(&n);
    let a = Allocation {
        shared: set(&[2]),
        exclusive: [set(&[3, 4]), set(&[5])],
        ..Default::default()
    };
    let one = t.edit(&a, 3, 1, EditAction::Refund).unwrap();
    assert_eq!(one.removed, vec![3, 4]);
    assert_eq!(one.allocation.exclusive[1], set(&[5]));
    let both = t.edit(&a, 2, 0, EditAction::Refund).unwrap();
    assert_eq!(both.removed, vec![2, 3, 4, 5]);
}
#[test]
fn socket_paths_are_shared_and_budget_counts_the_larger_set() {
    let n = nodes();
    let mut t = tree(&n);
    let a = Allocation {
        shared: set(&[2]),
        exclusive: [set(&[3]), set(&[5])],
        ..Default::default()
    };
    let socket = t.edit(&a, 6, 1, EditAction::Allocate).unwrap();
    assert_eq!(socket.allocation.shared, set(&[2, 3, 6]));
    assert_eq!(socket.promoted, vec![3]);
    t.weapon_points_base = 1;
    assert_eq!(
        t.edit(&a, 4, 1, EditAction::Allocate).unwrap_err(),
        "weapon_point_budget"
    );
    t.weapon_points_base = 3;
    t.points_max = 2;
    assert_eq!(
        t.edit(&a, 4, 1, EditAction::Allocate).unwrap_err(),
        "passive_point_budget"
    );
}
#[test]
fn disconnected_nodes_and_incompatible_shared_imports_are_rejected() {
    let n = nodes();
    let t = tree(&n);
    assert_eq!(
        t.edit(&Allocation::default(), 7, 1, EditAction::Allocate)
            .unwrap_err(),
        "no_legal_path"
    );
    let a = Allocation {
        shared: set(&[4]),
        exclusive: [set(&[2, 3]), set(&[])],
        ..Default::default()
    };
    assert_eq!(t.validate(&a).unwrap_err(), "disconnected_shared_path");
}

#[test]
fn radius_grants_do_not_make_travel_bridges_and_refund_removes_both_sets() {
    let mut n = nodes();
    n[6].connections = vec![8];
    n.push(
        serde_json::from_value(serde_json::json!({"skill":8,"id":"outside","kind":"normal"}))
            .unwrap(),
    );
    let mut t = tree(&n);
    t.grants.push(Grant {
        source: 6,
        nodes: vec![7],
        roots: vec![],
    });
    let a = Allocation {
        shared: set(&[2, 3, 6]),
        exclusive: [set(&[7]), set(&[5])],
        ..Default::default()
    };
    t.validate(&a).unwrap();
    assert_eq!(
        t.edit(&a, 8, 1, EditAction::Allocate).unwrap_err(),
        "no_legal_path"
    );
    let refund = t.edit(&a, 6, 0, EditAction::Refund).unwrap();
    assert_eq!(refund.removed, vec![6, 7]);
    assert_eq!(refund.allocation.exclusive[1], set(&[5]));
    t.grants[0].roots = vec![7];
    assert!(t.edit(&a, 8, 1, EditAction::Allocate).is_ok());
}
#[test]
fn prerequisites_are_validated_and_refunded_even_when_physically_connected() {
    let mut n = nodes();
    n[3].unlock_constraint = Some(
        serde_json::from_value(serde_json::json!({"nodes":[5],"ascendancy":"Test1"})).unwrap(),
    );
    let mut t = tree(&n);
    let a = Allocation {
        shared: set(&[2, 3, 5]),
        exclusive: [set(&[]), set(&[])],
        ..Default::default()
    };
    assert_eq!(
        t.edit(&a, 4, 1, EditAction::Allocate).unwrap_err(),
        "no_legal_path"
    );
    t.ascendancy = Some("Test1".into());
    let a = t.edit(&a, 4, 1, EditAction::Allocate).unwrap().allocation;
    let result = t.edit(&a, 5, 0, EditAction::Refund).unwrap();
    assert_eq!(result.removed, vec![4, 5]);
}
#[test]
fn conversion_increases_only_weapon_budget_and_cannot_be_refunded_under_spent_points() {
    let mut n = nodes();
    n[4].stats = vec![
        "100 Passive Skill Points become [WeaponSetPassiveSkillPoints|Weapon Set Skill Points]"
            .into(),
    ];
    let mut t = tree(&n);
    t.weapon_points_base = 1;
    let a = Allocation {
        shared: set(&[2, 5]),
        exclusive: [set(&[3, 4]), set(&[])],
        ..Default::default()
    };
    assert_eq!(
        t.edit(&a, 5, 0, EditAction::Refund).unwrap_err(),
        "weapon_point_budget"
    );
    let result = t.edit(&a, 4, 0, EditAction::Promote).unwrap();
    assert_eq!(result.points_used, 4);
    assert_eq!(result.weapon_points_max, 101);
    assert_eq!(result.points_max, 10);
    assert_eq!(result.promoted, vec![3, 4]);
}

#[test]
fn a_mastery_cannot_be_added_without_an_effect_selection_or_used_as_travel() {
    let mut n = nodes();
    n[2].kind = pobr_data::catalog::PassiveNodeKind::Mastery;
    let t = tree(&n);
    assert_eq!(
        t.edit(&Allocation::default(), 3, 0, EditAction::Allocate)
            .unwrap_err(),
        "unsupported_node"
    );
    assert_eq!(
        t.edit(&Allocation::default(), 4, 0, EditAction::Allocate)
            .unwrap_err(),
        "no_legal_path"
    );
}

#[test]
fn conversion_disconnections_respect_sets_and_connected_jewel_grants() {
    let n = nodes();
    let mut t = tree(&n);
    let a = Allocation {
        shared: set(&[2, 6, 7]),
        exclusive: [set(&[3, 4]), set(&[5])],
        ..Default::default()
    };
    // Shared socket 6 cannot use weapon set 1's exclusive connector 3.
    assert_eq!(
        t.disconnected(&a),
        [set(&[6, 7]), set(&[]), set(&[]), set(&[])]
    );
    t.grants.push(Grant {
        source: 6,
        nodes: vec![7],
        roots: vec![],
    });
    assert_eq!(t.disconnected(&a)[0], set(&[6, 7]));
    let mut connected = a.clone();
    connected.shared.insert(3);
    connected.exclusive[0].remove(&3);
    assert_eq!(
        t.disconnected(&connected),
        [set(&[]), set(&[]), set(&[]), set(&[])]
    );
    assert_eq!(a.shared, set(&[2, 6, 7]));
}

#[test]
fn disconnected_conversion_can_be_explicitly_repaired_or_refunded() {
    let n = nodes();
    let t = tree(&n);
    let broken = Allocation {
        shared: set(&[2, 4]),
        ..Default::default()
    };
    let repair = t.edit(&broken, 4, 0, EditAction::Allocate).unwrap();
    assert_eq!(repair.allocation.shared, set(&[2, 3, 4]));
    assert_eq!(repair.added, vec![3]);
    let refund = t.edit(&broken, 4, 0, EditAction::Refund).unwrap();
    assert_eq!(refund.allocation.shared, set(&[2]));
    assert_eq!(refund.removed, vec![4]);
    assert_eq!(broken.shared, set(&[2, 4]));
    // An unrelated edit must not silently remove or accept the broken path.
    assert!(t.edit(&broken, 5, 0, EditAction::Allocate).is_err());
    let unknown = Allocation {
        shared: set(&[2, 999]),
        ..Default::default()
    };
    assert_eq!(
        t.edit(&unknown, 5, 0, EditAction::Allocate).unwrap_err(),
        "unknown_node"
    );
}

#[test]
fn granted_passive_points_extend_the_budget_and_refunds_cannot_remove_spent_grants() {
    let mut n = nodes();
    // PassiveSkills AscendancyDruid1Small1 grants 1 ordinary point.
    n[4].ascendancy_id = Some("Test1".into());
    n[4].stats = vec!["Grants 1 Passive Skill Point".into()];
    n[4].connections.clear();
    n.push(
        serde_json::from_value(serde_json::json!({
            "skill":8,"id":"ascendancy_root","kind":"ascendancy_start",
            "ascendancy_id":"Test1","connections":[5]
        }))
        .unwrap(),
    );
    let mut t = tree(&n);
    t.roots.insert(8);
    t.ascendancy = Some("Test1".into());
    t.points_max = 1;
    let before = Allocation {
        shared: set(&[2]),
        ..Default::default()
    };
    assert_eq!(
        t.edit(&before, 3, 0, EditAction::Allocate).unwrap_err(),
        "passive_point_budget"
    );
    assert_eq!(t.current_points(&before).unwrap().points_max, 1);
    let granted = t.edit(&before, 5, 0, EditAction::Allocate).unwrap();
    assert_eq!((granted.points_used, granted.points_max), (1, 2));
    let summary = t.current_points(&granted.allocation).unwrap();
    assert_eq!((summary.points_used, summary.points_max), (1, 2));
    let spent = t
        .edit(&granted.allocation, 3, 0, EditAction::Allocate)
        .unwrap();
    assert_eq!((spent.points_used, spent.points_max), (2, 2));
    assert_eq!(
        t.edit(&spent.allocation, 5, 0, EditAction::Refund)
            .unwrap_err(),
        "passive_point_budget"
    );
    let unspent = t.edit(&spent.allocation, 3, 0, EditAction::Refund).unwrap();
    assert_eq!(
        t.edit(&unspent.allocation, 5, 0, EditAction::Refund)
            .unwrap()
            .points_max,
        1
    );
}
#[test]
fn a_jewel_granted_start_is_implicit_and_never_stored() {
    // Split Personality style: a socketed jewel lets the build allocate from another
    // class's start (node 7 here, a class start whose data kind is "normal").
    let n: Vec<PassiveNodeDef> = serde_json::from_value(serde_json::json!([
     {"skill":1,"id":"root","kind":"normal","connections":[2]},
     {"skill":2,"id":"socket","kind":"jewel_socket"},
     {"skill":7,"id":"ranger596","kind":"normal","connections":[8]},
     {"skill":8,"id":"evasion","kind":"normal"}
    ]))
    .unwrap();
    let mut t = tree(&n);
    t.class_starts.insert(7);
    t.grants.push(Grant {
        source: 2,
        nodes: vec![],
        roots: vec![7],
    });
    let a = Allocation {
        shared: set(&[2]),
        exclusive: [set(&[]), set(&[])],
        ..Default::default()
    };
    for mode in 0..=2 {
        let result = t.edit(&a, 8, mode, EditAction::Allocate).unwrap();
        assert_eq!(result.added, vec![8], "mode {mode}");
        assert_eq!(result.path, vec![7, 8], "mode {mode}");
        assert!(!result.allocation.all().contains(&7), "mode {mode}");
    }
    // An import that already carried the granted start keeps it.
    let carried = Allocation {
        shared: set(&[2, 7]),
        exclusive: [set(&[]), set(&[])],
        ..Default::default()
    };
    let result = t.edit(&carried, 8, 0, EditAction::Allocate).unwrap();
    assert_eq!(result.allocation.shared, set(&[2, 7, 8]));
}

#[test]
fn third_weapon_set_allocations_require_unlock_and_share_weapon_point_budget() {
    // enable_third_weapon_set (Manifold Master, PassiveSkills 50042).
    let mut n = nodes();
    n[1].stats = vec!["Gain an additional [WeaponSets|Weapon Set]".into()];
    let t = tree(&n);
    // Without the unlocking passive in shared, mode 3 allocation is rejected.
    let locked = Allocation::default();
    assert_eq!(
        t.edit(&locked, 2, 3, EditAction::Allocate).unwrap_err(),
        "third_weapon_set_locked"
    );
    // Once unlocked in shared, set 3 can allocate, stays disjoint from sets 1 & 2,
    // and counts max(set1, set2, set3) toward points_used.
    let unlocked = Allocation {
        shared: set(&[2]),
        exclusive: [set(&[5]), set(&[])],
        exclusive_third: set(&[]),
    };
    let res = t.edit(&unlocked, 4, 3, EditAction::Allocate).unwrap();
    assert_eq!(res.allocation.exclusive_third, set(&[3, 4]));
    assert_eq!(res.weapon_points_used, [1, 0]);
    assert_eq!(res.third_weapon_points_used, Some(2));
    // 1 shared (node 2) + max(1, 0, 2) = 3 total points.
    assert_eq!(res.points_used, 3);
    // Set 2 cannot route through set 3's exclusive node 3.
    assert_eq!(
        t.edit(&res.allocation, 4, 2, EditAction::Allocate)
            .unwrap_err(),
        "no_legal_path"
    );
    // Set 3 cannot be refunded while in mode 1.
    assert_eq!(
        t.edit(&res.allocation, 3, 1, EditAction::Refund)
            .unwrap_err(),
        "wrong_weapon_set"
    );
    // Refunding set 3 removes only set 3 nodes and preserves set 1.
    let refunded = t.edit(&res.allocation, 3, 3, EditAction::Refund).unwrap();
    assert_eq!(refunded.removed, vec![3, 4]);
    assert_eq!(refunded.allocation.exclusive[0], set(&[5]));
    assert!(refunded.allocation.exclusive_third.is_empty());
    assert_eq!(refunded.third_weapon_points_used, Some(0));
}
