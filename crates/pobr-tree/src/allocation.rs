//! Connected shared and weapon-set allocations. A shared path cannot depend on
//! a node that disappears on weapon swap; each exclusive path uses its own set.
use pobr_data::catalog::{PassiveNodeDef, PassiveNodeKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "TreeAllocation"))]
pub struct Allocation {
    pub shared: BTreeSet<u32>,
    pub exclusive: [BTreeSet<u32>; 2],
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[cfg_attr(feature = "ts-rs", ts(as = "Option<BTreeSet<u32>>", optional))]
    pub exclusive_third: BTreeSet<u32>,
}
impl Allocation {
    pub fn exclusive_set(&self, set: usize) -> &BTreeSet<u32> {
        match set {
            0 => &self.exclusive[0],
            1 => &self.exclusive[1],
            2 => &self.exclusive_third,
            _ => panic!("weapon set index out of range: {set}"),
        }
    }
    pub fn exclusive_set_mut(&mut self, set: usize) -> &mut BTreeSet<u32> {
        match set {
            0 => &mut self.exclusive[0],
            1 => &mut self.exclusive[1],
            2 => &mut self.exclusive_third,
            _ => panic!("weapon set index out of range: {set}"),
        }
    }
    pub fn exclusive_sets(&self) -> [&BTreeSet<u32>; 3] {
        [
            &self.exclusive[0],
            &self.exclusive[1],
            &self.exclusive_third,
        ]
    }
    pub fn all(&self) -> BTreeSet<u32> {
        self.shared
            .iter()
            .chain(self.exclusive.iter().flatten())
            .chain(&self.exclusive_third)
            .copied()
            .collect()
    }
    pub fn active(&self, set: usize) -> BTreeSet<u32> {
        self.shared
            .union(self.exclusive_set(set))
            .copied()
            .collect()
    }
}
#[derive(Clone, Debug)]
pub struct Grant {
    pub source: u32,
    pub nodes: Vec<u32>,
    pub roots: Vec<u32>,
}
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "TreeEditAction"))]
pub enum EditAction {
    Allocate,
    Refund,
    Promote,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub struct AllocationPoints {
    pub points_used: u32,
    pub points_max: u32,
    pub weapon_points_used: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub third_weapon_points_used: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-rs", ts(rename = "TreeEditResult"))]
pub struct EditResult {
    pub allocation: Allocation,
    pub added: Vec<u32>,
    pub removed: Vec<u32>,
    pub promoted: Vec<u32>,
    pub path: Vec<u32>,
    pub points_used: u32,
    pub points_max: u32,
    pub weapon_points_used: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-rs", ts(optional))]
    pub third_weapon_points_used: Option<u32>,
    pub weapon_points_max: u32,
}

pub struct AllocationTree<'a> {
    pub nodes: BTreeMap<u32, &'a PassiveNodeDef>,
    pub roots: BTreeSet<u32>,
    pub class_starts: BTreeSet<u32>,
    pub ascendancy: Option<String>,
    pub grants: Vec<Grant>,
    pub points_max: u32,
    pub weapon_points_base: u32,
    pub allow_third_weapon_set: bool,
    adjacency: BTreeMap<u32, BTreeSet<u32>>,
}
impl<'a> AllocationTree<'a> {
    pub fn new(nodes: impl Iterator<Item = &'a PassiveNodeDef>) -> Self {
        let nodes: BTreeMap<_, _> = nodes.map(|n| (n.skill, n)).collect();
        let mut adjacency: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for n in nodes.values() {
            for other in &n.connections {
                if nodes
                    .get(other)
                    .is_some_and(|o| o.ascendancy_id == n.ascendancy_id)
                {
                    adjacency.entry(n.skill).or_default().insert(*other);
                    adjacency.entry(*other).or_default().insert(n.skill);
                }
            }
        }
        Self {
            nodes,
            adjacency,
            roots: BTreeSet::new(),
            class_starts: BTreeSet::new(),
            ascendancy: None,
            grants: vec![],
            points_max: 0,
            weapon_points_base: 0,
            allow_third_weapon_set: false,
        }
    }
    fn has_third_weapon_set(&self, a: &Allocation) -> bool {
        self.allow_third_weapon_set
            || a.shared.iter().any(|id| {
                self.nodes.get(id).is_some_and(|node| {
                    node.stats.iter().any(|line| {
                        line.replace("[WeaponSets|Weapon Set]", "Weapon Set")
                            .trim()
                            .eq_ignore_ascii_case("gain an additional weapon set")
                    })
                })
            })
    }
    fn eligible(&self, id: u32, allocated: &BTreeSet<u32>) -> bool {
        let Some(n) = self.nodes.get(&id) else {
            return false;
        };
        if n.ascendancy_id.is_some() && n.ascendancy_id != self.ascendancy {
            return false;
        }
        n.unlock_constraint.as_ref().is_none_or(|c| {
            c.ascendancy
                .as_ref()
                .is_none_or(|a| self.ascendancy.as_ref() == Some(a))
                && c.nodes.iter().all(|id| allocated.contains(id))
        })
    }
    fn shared_only(&self, id: u32) -> bool {
        self.nodes.get(&id).is_some_and(|n| {
            n.ascendancy_id.is_some()
                || self.class_starts.contains(&id)
                || matches!(
                    n.kind,
                    PassiveNodeKind::Keystone
                        | PassiveNodeKind::JewelSocket
                        | PassiveNodeKind::AscendancyStart
                )
        })
    }
    fn access(&self, allocated: &BTreeSet<u32>) -> (BTreeSet<u32>, BTreeSet<u32>, BTreeSet<u32>) {
        let mut roots = self.roots.clone();
        let mut connected = BTreeSet::new();
        loop {
            let before = roots.len();
            let mut queue: VecDeque<_> = roots.iter().copied().collect();
            let mut seen = roots.clone();
            while let Some(id) = queue.pop_front() {
                if allocated.contains(&id) {
                    connected.insert(id);
                }
                if self
                    .nodes
                    .get(&id)
                    .is_some_and(|n| n.kind == PassiveNodeKind::Mastery)
                {
                    continue;
                }
                for next in self.adjacency.get(&id).into_iter().flatten() {
                    if allocated.contains(next)
                        && self.eligible(*next, allocated)
                        && (!self.class_starts.contains(next) || roots.contains(next))
                        && seen.insert(*next)
                    {
                        queue.push_back(*next);
                    }
                }
            }
            for grant in &self.grants {
                if connected.contains(&grant.source) {
                    roots.extend(&grant.roots);
                }
            }
            if roots.len() == before {
                break;
            }
        }
        let free = self
            .grants
            .iter()
            .filter(|g| connected.contains(&g.source))
            .flat_map(|g| g.nodes.iter())
            .filter(|id| self.eligible(**id, allocated))
            .copied()
            .collect();
        (connected, free, roots)
    }
    fn reachable(&self, allocated: &BTreeSet<u32>) -> BTreeSet<u32> {
        let (mut connected, free, _) = self.access(allocated);
        connected.extend(free.intersection(allocated));
        connected
    }
    /// Disconnected points in the shared path and each exclusive path. Inspection
    /// never refunds them: conversion previews must show the player every loss.
    pub fn disconnected(&self, a: &Allocation) -> [BTreeSet<u32>; 4] {
        [
            a.shared
                .difference(&self.reachable(&a.shared))
                .copied()
                .collect(),
            a.exclusive[0]
                .difference(&self.reachable(&a.active(0)))
                .copied()
                .collect(),
            a.exclusive[1]
                .difference(&self.reachable(&a.active(1)))
                .copied()
                .collect(),
            a.exclusive_third
                .difference(&self.reachable(&a.active(2)))
                .copied()
                .collect(),
        ]
    }

    fn validate_nodes(&self, a: &Allocation) -> Result<(), String> {
        let sets = a.exclusive_sets();
        if sets.iter().any(|s| !a.shared.is_disjoint(s))
            || !sets[0].is_disjoint(sets[1])
            || !sets[0].is_disjoint(sets[2])
            || !sets[1].is_disjoint(sets[2])
        {
            return Err("overlapping_allocations".into());
        }
        if a.all().iter().any(|id| !self.nodes.contains_key(id)) {
            return Err("unknown_node".into());
        }
        if sets.into_iter().flatten().any(|id| self.shared_only(*id)) {
            return Err("shared_only_node".into());
        }
        Ok(())
    }

    pub fn validate(&self, a: &Allocation) -> Result<(), String> {
        self.validate_nodes(a)?;
        if !a.shared.is_subset(&self.reachable(&a.shared)) {
            return Err("disconnected_shared_path".into());
        }
        for set in 0..3 {
            if !a
                .exclusive_set(set)
                .is_subset(&self.reachable(&a.active(set)))
            {
                return Err("disconnected_weapon_path".into());
            }
        }
        Ok(())
    }
    fn route(&self, a: &Allocation, target: u32, mode: u8) -> Option<Vec<u32>> {
        let allocated = if mode == 0 {
            a.shared.clone()
        } else {
            a.active(usize::from(mode - 1))
        };
        // Shared allocation may promote existing exclusive travel points.
        let blocked: BTreeSet<u32> = if mode == 0 {
            BTreeSet::new()
        } else {
            let target_set = usize::from(mode - 1);
            (0..3)
                .filter(|&set| set != target_set)
                .flat_map(|set| a.exclusive_set(set).iter().copied())
                .collect()
        };
        let (connected, free, roots) = self.access(&allocated);
        if free.contains(&target) && !blocked.contains(&target) && self.eligible(target, &allocated)
        {
            return Some(vec![target]);
        }
        let mut sources = connected;
        sources.extend(roots.iter());
        let mut previous: BTreeMap<u32, u32> = BTreeMap::new();
        let mut visited = sources.clone();
        let mut queue: VecDeque<_> = sources.into_iter().collect();
        while let Some(id) = queue.pop_front() {
            if id == target {
                let mut path = vec![id];
                let mut at = id;
                while let Some(parent) = previous.get(&at) {
                    path.push(*parent);
                    at = *parent;
                }
                path.reverse();
                return Some(path);
            }
            if self
                .nodes
                .get(&id)
                .is_some_and(|n| n.kind == PassiveNodeKind::Mastery)
            {
                continue;
            }
            for next in self.adjacency.get(&id).into_iter().flatten() {
                if blocked.contains(next)
                    || !self.eligible(*next, &allocated)
                    || (self.class_starts.contains(next) && !roots.contains(next))
                {
                    continue;
                }
                if visited.insert(*next) {
                    previous.insert(*next, id);
                    queue.push_back(*next);
                }
            }
        }
        None
    }
    fn spend(&self, a: &Allocation) -> (u32, [u32; 3], u32, u32) {
        let mut regular = 0;
        let mut ascendancy = 0;
        let mut weapon_max = self.weapon_points_base;
        for id in &a.shared {
            let n = self.nodes[id];
            if self.roots.contains(id)
                || self.class_starts.contains(id)
                || n.kind == PassiveNodeKind::AscendancyStart
            {
                continue;
            }
            if n.ascendancy_id.is_some() {
                ascendancy += 1;
            } else {
                regular += 1;
            }
            // The game's Weapon Master wording converts existing points; it does
            // not grant additional ordinary passives.
            for line in &n.stats {
                let line = line.replace(
                    "[WeaponSetPassiveSkillPoints|Weapon Set Skill Points]",
                    "Weapon Set Skill Points",
                );
                if let Some(value) = line
                    .strip_suffix(" Passive Skill Points become Weapon Set Skill Points")
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    weapon_max += value;
                }
            }
        }
        let sets = [
            a.exclusive[0].len() as u32,
            a.exclusive[1].len() as u32,
            a.exclusive_third.len() as u32,
        ];
        (
            regular + sets[0].max(sets[1]).max(sets[2]),
            sets,
            weapon_max,
            ascendancy,
        )
    }
    fn granted_points(&self, a: &Allocation) -> u32 {
        // PassiveSkills grants ordinary points on the shared ascendancy tree.
        a.shared
            .iter()
            .flat_map(|id| &self.nodes[id].stats)
            .filter_map(|line| {
                line.strip_prefix("Grants ")
                    .and_then(|text| {
                        text.strip_suffix(" Passive Skill Point")
                            .or_else(|| text.strip_suffix(" Passive Skill Points"))
                    })
                    .and_then(|value| value.parse::<u32>().ok())
            })
            .sum()
    }
    fn point_limit(&self, a: &Allocation) -> u32 {
        self.points_max.saturating_add(self.granted_points(a))
    }

    /// Count the current allocation even if an imported path is disconnected.
    pub fn current_points(&self, a: &Allocation) -> Option<AllocationPoints> {
        self.validate_nodes(a).ok()?;
        let (points_used, sets, _, _) = self.spend(a);
        let third_weapon_points_used =
            (self.has_third_weapon_set(a) || sets[2] > 0).then_some(sets[2]);
        Some(AllocationPoints {
            points_used,
            points_max: self.point_limit(a),
            weapon_points_used: [sets[0], sets[1]],
            third_weapon_points_used,
        })
    }

    pub fn edit(
        &self,
        before: &Allocation,
        target: u32,
        mode: u8,
        action: EditAction,
    ) -> Result<EditResult, String> {
        if mode > 3 {
            return Err("invalid_mode".into());
        }
        if mode == 3 && !matches!(action, EditAction::Refund) && !self.has_third_weapon_set(before)
        {
            return Err("third_weapon_set_locked".into());
        }
        if let Err(reason) = self.validate(before)
            && !matches!(
                reason.as_str(),
                "disconnected_shared_path" | "disconnected_weapon_path"
            )
        {
            return Err(reason);
        }
        // A historical conversion may retain disconnected points for review.
        // Allow an explicit repair/refund, but validate the complete result below.
        if !self.nodes.contains_key(&target) {
            return Err("unknown_node".into());
        }
        if self.roots.contains(&target) || self.class_starts.contains(&target) {
            return Err("protected_root".into());
        }
        // Masteries require an effect choice, which this path-only editor does not supply.
        if !matches!(action, EditAction::Refund)
            && !before.all().contains(&target)
            && self.nodes[&target].kind == PassiveNodeKind::Mastery
        {
            return Err("unsupported_node".into());
        }
        // Class starts and jewel-granted starts are implicit: a route may begin at one,
        // but it is never stored or paid for unless the import carried it.
        let implicit: BTreeSet<u32> = self
            .roots
            .iter()
            .chain(self.grants.iter().flat_map(|g| g.roots.iter()))
            .copied()
            .collect();
        let mut next = before.clone();
        let mut path = vec![];
        match action {
            EditAction::Refund => {
                if !before.all().contains(&target) {
                    return Err("not_allocated".into());
                }
                if !before.shared.contains(&target)
                    && mode > 0
                    && !before
                        .exclusive_set(usize::from(mode - 1))
                        .contains(&target)
                {
                    return Err("wrong_weapon_set".into());
                }
                next.shared.remove(&target);
                for set in 0..3 {
                    next.exclusive_set_mut(set).remove(&target);
                }
                loop {
                    let reachable = self.reachable(&next.shared);
                    if reachable == next.shared {
                        break;
                    }
                    next.shared = reachable;
                }
                for set in 0..3 {
                    loop {
                        let reachable = self.reachable(&next.active(set));
                        let old = next.exclusive_set(set).len();
                        next.exclusive_set_mut(set)
                            .retain(|id| reachable.contains(id));
                        if next.exclusive_set(set).len() == old {
                            break;
                        }
                    }
                }
            }
            EditAction::Allocate | EditAction::Promote => {
                if matches!(action, EditAction::Promote) && !before.all().contains(&target) {
                    return Err("not_allocated".into());
                }
                let effective = if matches!(action, EditAction::Promote) || self.shared_only(target)
                {
                    0
                } else {
                    mode
                };
                path = self
                    .route(before, target, effective)
                    .ok_or("no_legal_path")?;
                if effective == 0 {
                    for id in &path {
                        next.shared.insert(*id);
                        for set in 0..3 {
                            next.exclusive_set_mut(set).remove(id);
                        }
                    }
                } else {
                    if let Some(split_idx) = path.iter().rposition(|id| {
                        self.shared_only(*id)
                            && !before.shared.contains(id)
                            && !implicit.contains(id)
                    }) {
                        let shared_target = path[split_idx];
                        let shared_path = self
                            .route(before, shared_target, 0)
                            .ok_or("no_shared_path")?;
                        for id in &shared_path {
                            next.shared.insert(*id);
                            for set in 0..3 {
                                next.exclusive_set_mut(set).remove(id);
                            }
                        }
                        let mut combined = shared_path;
                        for id in path.into_iter().skip(split_idx + 1) {
                            if !combined.contains(&id) {
                                combined.push(id);
                            }
                        }
                        path = combined;
                    }
                    for id in &path {
                        if !next.shared.contains(id) && !implicit.contains(id) {
                            next.exclusive_set_mut(usize::from(effective - 1))
                                .insert(*id);
                        }
                    }
                }
                // Retain only implicit starts that the import explicitly carried.
                next.shared
                    .retain(|id| !implicit.contains(id) || before.shared.contains(id));
            }
        }
        self.validate(&next)?;
        let (used, sets, max, asc) = self.spend(&next);
        let (old_used, old_sets, old_max, old_asc) = self.spend(before);
        // An over-budget import can be reduced, but an edit may not worsen it.
        let points_max = self.point_limit(&next);
        let old_points_max = self.point_limit(before);
        if used > points_max && (used > old_used || points_max < old_points_max) {
            return Err("passive_point_budget".into());
        }
        if asc > 8 && asc > old_asc {
            return Err("ascendancy_point_budget".into());
        }
        if (0..3).any(|i| sets[i] > max && (sets[i] > old_sets[i] || max < old_max)) {
            return Err("weapon_point_budget".into());
        }
        let all = next.all();
        let old_all = before.all();
        let third_weapon_points_used =
            (self.has_third_weapon_set(&next) || sets[2] > 0).then_some(sets[2]);
        Ok(EditResult {
            added: all.difference(&old_all).copied().collect(),
            removed: old_all.difference(&all).copied().collect(),
            promoted: next
                .shared
                .difference(&before.shared)
                .filter(|id| old_all.contains(id))
                .copied()
                .collect(),
            allocation: next,
            path,
            points_used: used,
            points_max,
            weapon_points_used: [sets[0], sets[1]],
            third_weapon_points_used,
            weapon_points_max: max,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[u32]) -> BTreeSet<u32> {
        ids.iter().copied().collect()
    }

    /// Graph where weapon set 1 (`10 -> 11 -> 2`) reaches socket `4` via `2 -> 3 -> 4`
    /// (2 hops from `2`), while the shortest shared path from root `1` to `4` is
    /// `1 -> 5 -> 8 -> 4` (3 hops vs 5 hops through `10 -> 11 -> 2 -> 3 -> 4`).
    fn alternate_shared_prefix_nodes(prefix_kind: &str) -> Vec<PassiveNodeDef> {
        serde_json::from_value(serde_json::json!([
            {"skill": 1, "id": "root", "kind": "normal", "connections": [10, 5]},
            {"skill": 10, "id": "w1", "kind": "normal", "connections": [11]},
            {"skill": 11, "id": "w2", "kind": "normal", "connections": [2]},
            {"skill": 2, "id": "w3", "kind": "normal", "connections": [3]},
            {"skill": 3, "id": "stale_prefix", "kind": prefix_kind, "connections": [4]},
            {"skill": 4, "id": "socket", "kind": "jewel_socket", "connections": [6, 8]},
            {"skill": 5, "id": "s1", "kind": "normal", "connections": [8]},
            {"skill": 8, "id": "s2", "kind": "normal", "connections": [4]},
            {"skill": 6, "id": "target", "kind": "normal"}
        ]))
        .unwrap()
    }

    fn make_tree(nodes: &[PassiveNodeDef]) -> AllocationTree<'_> {
        let mut t = AllocationTree::new(nodes.iter());
        t.roots.insert(1);
        t.class_starts.insert(1);
        t.points_max = 10;
        t.weapon_points_base = 5;
        t
    }

    #[test]
    fn weapon_set_crossing_shared_only_discards_stale_prefix_and_keeps_bfs_order() {
        let nodes = alternate_shared_prefix_nodes("normal");
        let tree = make_tree(&nodes);
        let before = Allocation {
            shared: set(&[]),
            exclusive: [set(&[10, 11, 2]), set(&[])],
            ..Default::default()
        };

        let result = tree.edit(&before, 6, 1, EditAction::Allocate).unwrap();

        assert_eq!(result.allocation.shared, set(&[4, 5, 8]));
        assert_eq!(result.allocation.exclusive[0], set(&[2, 6, 10, 11]));
        assert!(
            !result.allocation.all().contains(&3),
            "stale prefix node 3 must not be wasted into exclusive"
        );
        assert_eq!(
            result.path,
            vec![1, 5, 8, 4, 6],
            "EditResult.path must preserve BFS traversal order"
        );
    }

    #[test]
    fn earlier_shared_only_node_on_discarded_prefix_is_not_placed_in_exclusive() {
        let nodes = alternate_shared_prefix_nodes("keystone");
        let tree = make_tree(&nodes);
        let before = Allocation {
            shared: set(&[]),
            exclusive: [set(&[10, 11, 2]), set(&[])],
            ..Default::default()
        };

        let result = tree.edit(&before, 6, 1, EditAction::Allocate).unwrap();

        assert_eq!(result.allocation.shared, set(&[4, 5, 8]));
        assert_eq!(result.allocation.exclusive[0], set(&[2, 6, 10, 11]));
        assert!(!result.allocation.all().contains(&3));
        assert_eq!(result.path, vec![1, 5, 8, 4, 6]);
    }

    #[test]
    fn shared_path_overlapping_suffix_deduplicates_without_losing_order() {
        // Weapon set 1 (`10 -> 11 -> 12 -> 2`) reaches target `6` via `2 -> 4 -> 6` (2 hops),
        // crossing socket `4`. From root `1` alone, the shortest shared path to socket `4` is
        // `1 -> 5 -> 8 -> 6 -> 4` (4 hops vs 5 hops through `10 -> 11 -> 12 -> 2 -> 4`),
        // which already traverses suffix node `6`.
        let nodes: Vec<PassiveNodeDef> = serde_json::from_value(serde_json::json!([
            {"skill": 1, "id": "root", "kind": "normal", "connections": [10, 5]},
            {"skill": 10, "id": "w1", "kind": "normal", "connections": [11]},
            {"skill": 11, "id": "w2", "kind": "normal", "connections": [12]},
            {"skill": 12, "id": "w3", "kind": "normal", "connections": [2]},
            {"skill": 2, "id": "w4", "kind": "normal", "connections": [4]},
            {"skill": 4, "id": "socket", "kind": "jewel_socket", "connections": [6]},
            {"skill": 5, "id": "s1", "kind": "normal", "connections": [8]},
            {"skill": 8, "id": "s2", "kind": "normal", "connections": [6]},
            {"skill": 6, "id": "target", "kind": "normal"}
        ]))
        .unwrap();
        let tree = make_tree(&nodes);
        let before = Allocation {
            shared: set(&[]),
            exclusive: [set(&[10, 11, 12, 2]), set(&[])],
            ..Default::default()
        };

        let result = tree.edit(&before, 6, 1, EditAction::Allocate).unwrap();

        assert_eq!(result.allocation.shared, set(&[4, 5, 6, 8]));
        assert_eq!(result.allocation.exclusive[0], set(&[2, 10, 11, 12]));
        assert_eq!(result.path, vec![1, 5, 8, 6, 4]);
    }

    #[test]
    fn jewel_granted_free_node_in_other_weapon_set_returns_no_legal_path() {
        let nodes: Vec<PassiveNodeDef> = serde_json::from_value(serde_json::json!([
            {"skill": 1, "id": "root", "kind": "normal", "connections": [2]},
            {"skill": 2, "id": "socket", "kind": "jewel_socket"},
            {"skill": 9, "id": "free_notable", "kind": "notable"}
        ]))
        .unwrap();
        let mut tree = make_tree(&nodes);
        tree.grants.push(Grant {
            source: 2,
            nodes: vec![9],
            roots: vec![],
        });
        let before = Allocation {
            shared: set(&[2]),
            exclusive: [set(&[9]), set(&[])],
            ..Default::default()
        };

        // Node 9 is jewel-granted free, but already allocated in weapon set 1;
        // attempting to allocate it in weapon set 2 must return `no_legal_path`.
        assert_eq!(
            tree.edit(&before, 9, 2, EditAction::Allocate).unwrap_err(),
            "no_legal_path"
        );
    }
}
