use std::collections::{BTreeMap, BTreeSet};

use pobr_core::{PassiveNodeRecord, Session};

use super::TreeScope;

pub(super) type Nodes = BTreeSet<u32>;

pub(super) struct Graph<'a> {
    nodes: BTreeMap<u32, &'a PassiveNodeRecord>,
    edges: BTreeMap<u32, Nodes>,
    start: Option<u32>,
    asc_start: Option<u32>,
    unlock_asc: Option<&'a str>,
    initially_unlocked: Nodes,
    sets: [Nodes; 3],
    exclusive: Nodes,
    protected: Nodes,
    allocated: Nodes,
}

fn occupied<T>(sockets: &[(u32, Vec<T>)]) -> impl Iterator<Item = u32> {
    sockets
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(id, _)| *id)
}

impl<'a> Graph<'a> {
    fn allocatable(n: &PassiveNodeRecord) -> bool {
        n.is_notable || n.is_keystone || n.is_jewel_socket || !n.stats.is_empty()
    }

    pub fn new(session: &'a Session, scope: TreeScope) -> Result<Self, String> {
        let pack = session.pack().ok_or("tree planning requires a game pack")?;
        let build = session.build();
        let allocated: Nodes = build.allocated_passives.iter().copied().collect();
        let positioned = pack.passives.iter().any(|n| n.pos.is_some());
        let asc = pack
            .passives
            .iter()
            .find(|n| Some(n.graph_id) == scope.ascendancy_start)
            .and_then(|n| n.ascendancy.as_ref());
        let unlock_asc = asc
            .map(String::as_str)
            .or_else(|| crate::active_ascendancy(pack, build));
        let nodes: BTreeMap<_, _> = pack
            .passives
            .iter()
            .filter(|n| {
                let is_allocated = allocated.contains(&n.graph_id);
                (!positioned || n.pos.is_some())
                    && !n.id.starts_with("QuestFlagRewardPassive")
                    && !n.name.starts_with("[DNT")
                    && (n.ascendancy.is_none() || n.ascendancy.as_ref() == asc)
                    && (is_allocated
                        || (!n.is_blighted
                            && crate::unlock_constraint_satisfied(n, unlock_asc, &allocated)
                            && !crate::multiple_choice_conflict(pack, n, &allocated)))
                    // Statless mastery markers can link several clusters in the client graph.
                    // Keep real starts and ascendancy routing nodes out of this filter.
                    && ((scope.class_starts.contains(&n.graph_id)
                        && (pack.classes.values().any(|c| c.start_node == Some(n.graph_id))
                            || !pobr_core::is_decorative_mastery_passive(n)))
                        || (!n.name.trim().is_empty()
                            && (n.ascendancy.is_some() || Self::allocatable(n))))
            })
            .map(|n| (n.graph_id, n))
            .collect();
        let start = scope.start_node.filter(|id| {
            scope.class_starts.contains(id) && nodes.get(id).is_some_and(|n| n.ascendancy.is_none())
        });
        let asc_start = scope
            .ascendancy_start
            .filter(|id| asc.is_some() && nodes.contains_key(id));
        if start != scope.start_node || asc_start != scope.ascendancy_start {
            return Err("invalid tree start".into());
        }

        // GamePack stores each edge once. Starts can seed a path but never be crossed.
        let mut edges = BTreeMap::<u32, Nodes>::new();
        for (&id, node) in &nodes {
            for &to in &node.connections {
                if nodes
                    .get(&to)
                    .is_none_or(|n| n.ascendancy != node.ascendancy)
                {
                    continue;
                }
                for (a, b) in [(id, to), (to, id)] {
                    if !scope.class_starts.contains(&b) && Some(b) != asc_start {
                        edges.entry(a).or_default().insert(b);
                    }
                }
            }
        }
        let mut protected = scope.protected_ids;
        protected.extend(occupied(&build.socketed_jewels));
        protected.extend(occupied(&build.socketed_jewel_anoints));
        protected.extend(build.radius_jewel_grants.iter().map(|g| g.0));
        // Track currently allocated constrained nodes whose prerequisites are satisfied so
        // refunds/cuts never strand them while pre-existing broken trees stay editable.
        let initially_unlocked: Nodes = allocated
            .iter()
            .copied()
            .filter(|id| {
                nodes.get(id).is_some_and(|n| {
                    n.unlock_constraint.is_some()
                        && crate::unlock_constraint_satisfied(n, unlock_asc, &allocated)
                })
            })
            .collect();
        Ok(Self {
            nodes,
            edges,
            start,
            asc_start,
            unlock_asc,
            initially_unlocked,
            protected,
            exclusive: scope.weapon_sets.iter().flatten().copied().collect(),
            sets: scope.weapon_sets,
            allocated,
        })
    }

    fn unlocks_intact(&self, remaining: &Nodes) -> bool {
        self.initially_unlocked
            .iter()
            .filter(|id| remaining.contains(id))
            .all(|id| {
                self.nodes.get(id).is_none_or(|n| {
                    crate::unlock_constraint_satisfied(n, self.unlock_asc, remaining)
                })
            })
    }

    fn connected(&self, root: u32, allocated: &Nodes, blocked: &Nodes) -> Nodes {
        let mut seen = Nodes::from([root]);
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            for &next in self.edges.get(&id).into_iter().flatten() {
                if allocated.contains(&next) && !blocked.contains(&next) && seen.insert(next) {
                    stack.push(next);
                }
            }
        }
        seen
    }

    // Only connected allocations are free anchors. Passing an isolated anoint
    // must not erase the travel prefix to reach it.
    pub fn paths(&self, added: &[u32], removed: &[u32], limit: usize) -> BTreeMap<u32, Vec<u32>> {
        let swap = !removed.is_empty();
        let mut allocated = self.allocated.clone();
        for id in removed {
            allocated.remove(id);
        }
        allocated.extend(added);
        let mut blocked = self.exclusive.clone();
        if !swap {
            blocked.retain(|id| !allocated.contains(id));
        }
        blocked.extend(removed);
        let mut anchors = Nodes::new();
        if let Some(start) = self.start {
            anchors = self.connected(start, &allocated, &blocked);
        } else {
            // Browsing an unknown class can use its largest component, never for a refund.
            let mut seen = Nodes::new();
            for &id in &allocated {
                if seen.contains(&id) || self.nodes.get(&id).is_none_or(|n| n.ascendancy.is_some())
                {
                    continue;
                }
                let component = self.connected(id, &allocated, &blocked);
                seen.extend(&component);
                if component.len() > anchors.len() {
                    anchors = component;
                }
            }
        }
        if !swap && let Some(start) = self.asc_start {
            anchors.extend(self.connected(start, &allocated, &blocked));
        }
        let mut frontier: Vec<_> = anchors.iter().copied().collect();
        let mut paths = BTreeMap::<u32, Vec<u32>>::new();
        for _ in 0..limit {
            if frontier.is_empty() {
                break;
            }
            for id in std::mem::take(&mut frontier) {
                for &next in self.edges.get(&id).into_iter().flatten() {
                    if blocked.contains(&next) || !anchors.insert(next) {
                        continue;
                    }
                    let mut path = paths.get(&id).cloned().unwrap_or_default();
                    path.push(next);
                    paths.insert(next, path);
                    frontier.push(next);
                }
            }
        }
        let chosen_parents: Nodes = allocated
            .iter()
            .filter_map(|id| self.nodes.get(id)?.multiple_choice_parent)
            .collect();
        paths.retain(|id, path| {
            let node = self.nodes[id];
            if allocated.contains(id)
                || !Self::allocatable(node)
                || node
                    .multiple_choice_parent
                    .is_some_and(|p| chosen_parents.contains(&p))
            {
                return false;
            }
            // Ensure every step along the path satisfies its unlock_constraint given the
            // remaining allocated set plus earlier nodes on the same path.
            if !path
                .iter()
                .any(|s| self.nodes[s].unlock_constraint.is_some())
            {
                return true;
            }
            let mut active = allocated.clone();
            for step in path.iter().copied() {
                if !crate::unlock_constraint_satisfied(self.nodes[&step], self.unlock_asc, &active)
                {
                    return false;
                }
                active.insert(step);
            }
            true
        });
        paths
    }

    pub fn candidates(
        &self,
        added: &[u32],
        removed: &[u32],
        limit: usize,
        small: usize,
        cap: usize,
    ) -> Vec<Vec<u32>> {
        let mut paths: Vec<_> = self
            .paths(added, removed, limit)
            .into_iter()
            .filter_map(|(id, path)| {
                let n = self.nodes[&id];
                let major = n.is_notable || n.is_keystone;
                (!n.is_jewel_socket
                    && (major || path.len() <= small)
                    && !path.iter().any(|id| self.allocated.contains(id)))
                .then_some((!major, path.len(), id, path))
            })
            .collect();
        paths.sort_unstable();
        paths
            .into_iter()
            .take(cap)
            .map(|(_, _, _, path)| path)
            .collect()
    }

    pub fn bridges(&self) -> Nodes {
        let Some(start) = self.start else {
            return Nodes::new();
        };
        let shared = &self.allocated - &self.exclusive;
        let mut bridges = Nodes::new();
        for nodes in std::iter::once(shared.clone()).chain(
            self.sets
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| &shared | s),
        ) {
            let before = self.connected(start, &nodes, &Nodes::new());
            for &id in before.intersection(&self.allocated) {
                if self.connected(start, &nodes, &Nodes::from([id])).len() + 1 < before.len()
                    || !self.unlocks_intact(&(&self.allocated - &Nodes::from([id])))
                {
                    bridges.insert(id);
                }
            }
        }
        bridges
    }

    // Cutting a bridge refunds the detached branch. Pre-existing islands never
    // contribute points. Check each weapon set separately, including inactive sets.
    pub fn cuts(&self, previous: &[u32], limit: usize) -> Vec<Vec<u32>> {
        let Some(start) = self.start else {
            return Vec::new();
        };
        let mut shared = &self.allocated - &self.exclusive;
        shared.retain(|id| !previous.contains(id));
        let before = self.connected(start, &shared, &Nodes::new());
        let sets: Vec<_> = self
            .sets
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| {
                let nodes = &shared | s;
                let count = self.connected(start, &nodes, &Nodes::new()).len();
                let intact = self.unlocks_intact(&nodes);
                (nodes, count, intact)
            })
            .collect();
        let mut cuts = Vec::new();
        for &id in &before {
            if id == start {
                continue;
            }
            let kept = self.connected(start, &shared, &Nodes::from([id]));
            let cut = &before - &kept;
            if cut.len() > limit
                || !cut.is_disjoint(&self.protected)
                || cut.iter().any(|n| !Self::allocatable(self.nodes[n]))
                || !self.unlocks_intact(&(&self.allocated - &cut))
            {
                continue;
            }
            if sets.iter().all(|(nodes, count, intact)| {
                self.connected(start, nodes, &cut).len() + cut.len() == *count
                    && (!*intact || self.unlocks_intact(&(nodes - &cut)))
            }) {
                let mut ids = previous.to_vec();
                ids.push(id);
                ids.extend(cut.into_iter().filter(|&n| n != id));
                cuts.push(ids);
            }
        }
        cuts
    }
}
