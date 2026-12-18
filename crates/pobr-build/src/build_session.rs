//! Editable calculation inputs retained across calculations, not a reusable calc environment.

use std::collections::BTreeMap;

use pobr_data::build_config::CustomModifierBlock;
use pobr_data::item::{EquipmentSlot, Item};
use pobr_data::passive_tree::{AttributeChoice, NodeId};
use pobr_rules::rules::config_interpreter::ConfigInputValue;

use crate::build::{CharacterIdentity, JewelSocket, RadiusJewel, SocketGroup, WeaponSet};
use crate::{Build, BuildConfig, default_quest_stat_reward_texts, quest_reward_lines};

#[derive(Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum EquipmentTarget {
    Active,
    Alternate,
    Third,
}

/// A tree-socket jewel parsed once at session start, kept in the override input's
/// order so re-partitioning after a tree edit reproduces `apply_build_overrides`
/// exactly: active sockets join `build.jewels` (in input order, after equipment
/// jewels), unallocated sockets stay in `granted_socket_jewels` (likewise), and
/// radius directives track the active ones.
pub struct TreeJewelRecord {
    pub socket_node: u32,
    pub item: Item,
    pub radius: Option<RadiusJewel>,
}

/// Facts the session keeps about the build as it was imported, before any
/// override: patch operations that clear a field restore these baselines.
pub struct BuildBaseline {
    pub character: CharacterIdentity,
    pub main_socket_group: Option<usize>,
    /// The session started from a build code: `import_build_with_allocated_nodes`
    /// then derives the other weapon set's allocation from the override itself,
    /// so a tree edit without a weapon-swap context replaces it wholesale.
    pub allocation_drives_other_set_nodes: bool,
}

pub enum BuildPatch {
    /// Replace one explicit config override. Removing it restores the imported input or game default.
    ConfigInput {
        key: String,
        value: Option<ConfigInputValue>,
    },
    /// Wholesale replace the editable custom modifier blocks (`None` restores the
    /// imported inputs, matching a request that omits the override).
    CustomModifierBlocks(Option<Vec<CustomModifierBlock>>),
    /// Replace or clear one already-parsed slot in the selected equipment context.
    EquipmentSlot {
        target: EquipmentTarget,
        slot: EquipmentSlot,
        item: Option<Item>,
    },
    /// Wholesale multi-slot equipment edit. Absent sections stay unchanged;
    /// items are already parsed by the caller, which decides which slots changed.
    Equipment {
        active: Option<Vec<(EquipmentSlot, Option<Item>)>>,
        alternate: Option<Vec<(EquipmentSlot, Option<Item>)>>,
        third: Option<Vec<(EquipmentSlot, Option<Item>)>>,
        weapon_set: Option<WeaponSet>,
        exclusive_nodes: Option<[Vec<u32>; 2]>,
        third_exclusive_nodes: Option<Vec<u32>>,
        allocated_nodes: Option<Vec<NodeId>>,
        attribute_choices: Option<Vec<(NodeId, AttributeChoice)>>,
    },
    /// Wholesale passive-tree edit (point allocation and attribute small nodes).
    Tree {
        allocated_nodes: Option<Vec<NodeId>>,
        attribute_choices: Option<Vec<(NodeId, AttributeChoice)>>,
    },
    /// Wholesale skill-group edit. `main_socket_group` is 1-based (`Build`'s
    /// internal representation): `Some(Some(n))` selects it, `Some(None)`
    /// restores the imported build's selection.
    Skills {
        socket_groups: Option<Vec<SocketGroup>>,
        main_socket_group: Option<Option<usize>>,
    },
    /// Partial character-identity edit. `None` leaves the field unchanged,
    /// `Some(None)` restores the imported build's value, and `Some(Some(v))`
    /// sets it.
    Character {
        level: Option<Option<u32>>,
        class_name: Option<Option<String>>,
        ascendancy_name: Option<Option<String>>,
    },
    /// Several edits committed atomically: one calculation, one rollback.
    /// Sub-patches apply in order; disjoint edit groups never interfere.
    Compound(Vec<BuildPatch>),
    /// Calculation-only options changed (`mode_effective` / `enemy_tier` /
    /// `full_dps` live on the request, not the build): the build is untouched,
    /// but the recalculation still runs through the commit-or-rollback path.
    CalcOptions,
    /// Re-select already-parsed utility slots without touching their items.
    /// Ordered exactly like the originating input list; each entry names the
    /// slot's new active state. Slots without a parsed item are skipped (the
    /// caller validates first, so a skipped slot cannot lose an effect).
    FlaskActive(Vec<(String, bool)>),
}

#[derive(Default, Clone)]
pub struct ConfigOverrides {
    pub inputs: BTreeMap<String, ConfigInputValue>,
    pub custom_modifier_blocks: Option<Vec<CustomModifierBlock>>,
}

impl ConfigOverrides {
    pub fn apply(&self, config: &mut BuildConfig, localize: impl FnOnce(&str) -> String) {
        config.raw_inputs.values.extend(self.inputs.clone());
        if let Some(blocks) = &self.custom_modifier_blocks {
            config.raw_inputs.values.remove("customMods");
            let active: Vec<&str> = blocks
                .iter()
                .filter(|block| block.enabled && !block.text.trim().is_empty())
                .map(|block| block.text.as_str())
                .collect();
            if !active.is_empty() {
                config.raw_inputs.values.insert(
                    "customMods".into(),
                    ConfigInputValue::Text(active.join("\n")),
                );
            }
        }
        if let Some(ConfigInputValue::Text(text)) = config.raw_inputs.values.get_mut("customMods") {
            *text = localize(text);
        }

        // The global config lines carry quest rewards only. Rebuild them from the
        // effective raw inputs: an omitted Stat reward defaults to claimed, and
        // an Options reward injects its selected text. The interpreter excludes
        // these lines so they are not counted twice.
        let values = &config.raw_inputs.values;
        let mut quest_texts = default_quest_stat_reward_texts(|key| match values.get(key) {
            Some(ConfigInputValue::Bool(value)) => Some(*value),
            _ => None,
        });
        for (key, value) in values {
            if key.starts_with("quest")
                && let ConfigInputValue::Text(text) = value
            {
                quest_texts.extend(quest_reward_lines(text).map(String::from));
            }
        }
        config.global_modifier_texts = quest_texts;
    }
}

/// One imported/materialized build. Gear and other non-config inputs are already parsed.
pub struct BuildSession {
    build: Build,
    base_config: BuildConfig,
    baseline: BuildBaseline,
    overrides: ConfigOverrides,
    /// Retained weapon-set context (`weapon_swap.active` + exclusive nodes for sets 1..=3):
    /// tree edits recompute `inactive_weapon_set_nodes` from it exactly like the
    /// full override path. `None` when the session has no weapon-swap override.
    weapon_swap: Option<(WeaponSet, [Vec<u32>; 3])>,
    /// Tree-socket jewels in override input order; immutable for the session's
    /// lifetime (jewels are not editable), re-partitioned by tree edits.
    tree_jewels: Vec<TreeJewelRecord>,
}

impl BuildSession {
    pub fn new(
        mut build: Build,
        overrides: ConfigOverrides,
        baseline: BuildBaseline,
        weapon_swap: Option<(WeaponSet, [Vec<u32>; 3])>,
        tree_jewels: Vec<TreeJewelRecord>,
        localize: impl FnOnce(&str) -> String,
    ) -> Self {
        let base_config = build.config.clone();
        overrides.apply(&mut build.config, localize);
        Self {
            build,
            base_config,
            baseline,
            overrides,
            weapon_swap,
            tree_jewels,
        }
    }

    pub fn build(&self) -> &Build {
        &self.build
    }

    /// Recompute the inactive weapon sets' allocations exactly like
    /// `apply_build_overrides`: the active set's exclusive nodes drop out of the
    /// current allocation, and each inactive set's exclusive nodes join it.
    fn apply_weapon_set_nodes(&mut self) {
        let Some((active, exclusive)) = &self.weapon_swap else {
            if self.baseline.allocation_drives_other_set_nodes {
                // A build decoded with an allocation override derives each inactive
                // set's allocation from the override itself (no swap context).
                self.build.inactive_weapon_set_nodes.clear();
                for other_set in self.build.weapon_set.others() {
                    self.build
                        .inactive_weapon_set_nodes
                        .insert(other_set, self.build.tree.allocated_nodes.clone());
                }
            }
            return;
        };
        let shared_nodes: Vec<NodeId> = self
            .build
            .tree
            .allocated_nodes
            .iter()
            .copied()
            .filter(|node| !exclusive[active.index()].contains(&node.0))
            .collect();
        self.build.inactive_weapon_set_nodes.clear();
        for other_set in active.others() {
            let mut other_nodes = shared_nodes.clone();
            for &node in &exclusive[other_set.index()] {
                if !other_nodes.contains(&NodeId(node)) {
                    other_nodes.push(NodeId(node));
                }
            }
            self.build
                .inactive_weapon_set_nodes
                .insert(other_set, other_nodes);
        }
    }

    /// Re-partition the retained tree jewels by the current allocation, exactly
    /// like `apply_build_overrides`: equipment (and direct tree-socket) jewels
    /// keep their place, active tree sockets follow them in input order, and
    /// unallocated sockets wait in `granted_socket_jewels`.
    fn repartition_tree_jewels(&mut self) {
        if self.tree_jewels.is_empty() {
            return;
        }
        let allocated: std::collections::HashSet<u32> = self
            .build
            .tree
            .allocated_nodes
            .iter()
            .map(|node| node.0)
            .collect();
        let mut plain = Vec::new();
        let mut radius = Vec::new();
        let mut granted = Vec::new();
        for record in &self.tree_jewels {
            if !allocated.contains(&record.socket_node) {
                granted.push((
                    record.socket_node,
                    record.item.clone(),
                    record.radius.clone(),
                ));
                continue;
            }
            plain.push((JewelSocket::Node(record.socket_node), record.item.clone()));
            if let Some(radius_jewel) = &record.radius {
                radius.push(radius_jewel.clone());
            }
        }
        self.build
            .jewels
            .retain(|(socket, _)| !matches!(socket, JewelSocket::Node(_)));
        self.build.jewels.extend(plain);
        self.build.radius_jewels = radius;
        self.build.granted_socket_jewels = granted;
    }

    fn apply_tree(
        &mut self,
        allocated_nodes: Option<Vec<NodeId>>,
        attribute_choices: Option<Vec<(NodeId, AttributeChoice)>>,
    ) {
        let mut tree_changed = false;
        if let Some(nodes) = allocated_nodes {
            self.build.tree.allocated_nodes = nodes;
            tree_changed = true;
        }
        if let Some(choices) = attribute_choices {
            self.build.tree.attribute_overrides = choices.into_iter().collect();
        }
        if tree_changed {
            // The weapon-set exclusive allocations derive from the active set's
            // allocation; the tree jewels partition by it. Both follow exactly
            // the full override path's couplings.
            self.apply_weapon_set_nodes();
            self.repartition_tree_jewels();
        }
    }

    fn mutate(&mut self, patch: &BuildPatch, localize: impl Fn(&str) -> String) {
        match patch {
            BuildPatch::ConfigInput { key, value } => {
                match value {
                    Some(value) => self.overrides.inputs.insert(key.clone(), value.clone()),
                    None => self.overrides.inputs.remove(key),
                };
                self.build.config = self.base_config.clone();
                self.overrides.apply(&mut self.build.config, localize);
            }
            BuildPatch::CustomModifierBlocks(blocks) => {
                self.overrides.custom_modifier_blocks = blocks.clone();
                self.build.config = self.base_config.clone();
                self.overrides.apply(&mut self.build.config, localize);
            }
            BuildPatch::EquipmentSlot { target, slot, item } => match target {
                EquipmentTarget::Active => {
                    match item {
                        Some(item) => self.build.items.insert(*slot, item.clone()),
                        None => self.build.items.remove(slot),
                    };
                }
                EquipmentTarget::Alternate | EquipmentTarget::Third => {
                    let [alt_set, third_set] = self.build.weapon_set.others();
                    let set = if *target == EquipmentTarget::Alternate {
                        alt_set
                    } else {
                        third_set
                    };
                    match item {
                        Some(item) => {
                            self.build.set_inactive_weapon(set, *slot, item.clone());
                        }
                        None => {
                            if let Some(map) = self.build.inactive_weapons.get_mut(&set) {
                                map.remove(slot);
                                if map.is_empty() {
                                    self.build.inactive_weapons.remove(&set);
                                }
                            }
                        }
                    }
                }
            },
            BuildPatch::Equipment {
                active,
                alternate,
                third,
                weapon_set,
                exclusive_nodes,
                third_exclusive_nodes,
                allocated_nodes,
                attribute_choices,
            } => {
                // `alternate` and `third` mirror `CalculateBuildRequest`'s positional
                // `alternate_items`/`third_items` slots (`active.others()[0]` and `[1]`):
                // omitting either field means that JSON field stayed unchanged, so
                // re-keying `prev_alt`/`prev_third` onto `new_set.others()` keeps
                // `EditSession` identical to one-shot `calculate_build(&request)`.
                let old_set = self.build.weapon_set;
                let [old_alt, old_third] = old_set.others();
                let prev_alt = self
                    .weapon_swap
                    .as_ref()
                    .and_then(|_| self.build.inactive_weapons.remove(&old_alt));
                let prev_third = self
                    .weapon_swap
                    .as_ref()
                    .and_then(|_| self.build.inactive_weapons.remove(&old_third));
                if let Some(set) = weapon_set {
                    self.build.weapon_set = *set;
                }
                if let Some(items) = active {
                    self.build.items = items
                        .iter()
                        .filter_map(|(slot, item)| item.clone().map(|item| (*slot, item)))
                        .collect();
                }
                let [alt_set, third_set] = self.build.weapon_set.others();
                if self.weapon_swap.is_some() {
                    self.build.inactive_weapons.clear();
                    if let Some(map) = prev_alt {
                        self.build.inactive_weapons.insert(alt_set, map);
                    }
                    if let Some(map) = prev_third {
                        self.build.inactive_weapons.insert(third_set, map);
                    }
                } else if weapon_set.is_some() {
                    self.build
                        .inactive_weapons
                        .retain(|set, _| *set == alt_set || *set == third_set);
                }
                if let Some(items) = alternate {
                    let map: std::collections::HashMap<_, _> = items
                        .iter()
                        .filter_map(|(slot, item)| item.clone().map(|item| (*slot, item)))
                        .collect();
                    if map.is_empty() {
                        self.build.inactive_weapons.remove(&alt_set);
                    } else {
                        self.build.inactive_weapons.insert(alt_set, map);
                    }
                }
                if let Some(items) = third {
                    let map: std::collections::HashMap<_, _> = items
                        .iter()
                        .filter_map(|(slot, item)| item.clone().map(|item| (*slot, item)))
                        .collect();
                    if map.is_empty() {
                        self.build.inactive_weapons.remove(&third_set);
                    } else {
                        self.build.inactive_weapons.insert(third_set, map);
                    }
                }
                if weapon_set.is_some()
                    || exclusive_nodes.is_some()
                    || third_exclusive_nodes.is_some()
                {
                    // The op carries the weapon-set context wholesale per field:
                    // an absent field keeps the session's current value.
                    let active = weapon_set
                        .or_else(|| self.weapon_swap.as_ref().map(|(active, _)| *active))
                        .unwrap_or(self.build.weapon_set);
                    let mut exclusive = self
                        .weapon_swap
                        .as_ref()
                        .map(|(_, exclusive)| exclusive.clone())
                        .unwrap_or_else(|| [Vec::new(), Vec::new(), Vec::new()]);
                    if let Some([set1, set2]) = exclusive_nodes {
                        exclusive[0] = set1.clone();
                        exclusive[1] = set2.clone();
                    }
                    if let Some(set3) = third_exclusive_nodes {
                        exclusive[2] = set3.clone();
                    }
                    self.weapon_swap = Some((active, exclusive));
                    self.apply_weapon_set_nodes();
                }
                self.apply_tree(allocated_nodes.clone(), attribute_choices.clone());
            }
            BuildPatch::Tree {
                allocated_nodes,
                attribute_choices,
            } => {
                self.apply_tree(allocated_nodes.clone(), attribute_choices.clone());
            }
            BuildPatch::Skills {
                socket_groups,
                main_socket_group,
            } => {
                if let Some(groups) = socket_groups {
                    self.build.socket_groups = groups.clone();
                }
                if let Some(selection) = main_socket_group {
                    self.build.main_socket_group = selection.or(self.baseline.main_socket_group);
                }
            }
            BuildPatch::Character {
                level,
                class_name,
                ascendancy_name,
            } => {
                if let Some(level) = level {
                    self.build.character.level = level.unwrap_or(self.baseline.character.level);
                }
                if let Some(class_name) = class_name {
                    self.build.character.class_name = class_name
                        .clone()
                        .unwrap_or_else(|| self.baseline.character.class_name.clone());
                }
                if let Some(ascendancy_name) = ascendancy_name {
                    self.build.character.ascendancy_name = ascendancy_name
                        .clone()
                        .unwrap_or_else(|| self.baseline.character.ascendancy_name.clone());
                }
            }
            BuildPatch::Compound(patches) => {
                let localize: &dyn Fn(&str) -> String = &localize;
                for patch in patches {
                    self.mutate(patch, localize);
                }
            }
            BuildPatch::CalcOptions => {}
            BuildPatch::FlaskActive(slots) => {
                let mut seen = std::collections::HashSet::with_capacity(slots.len());
                let mut active = Vec::new();
                let mut inactive = Vec::new();
                for (name, selected) in slots {
                    if !seen.insert(name.as_str()) {
                        continue;
                    }
                    let item = self
                        .build
                        .utility_slots
                        .iter()
                        .chain(&self.build.inactive_utility_slots)
                        .find(|(slot, _)| slot == name)
                        .map(|(_, item)| item.clone());
                    let Some(item) = item else {
                        continue;
                    };
                    if *selected {
                        active.push((name.clone(), item));
                    } else {
                        inactive.push((name.clone(), item));
                    }
                }
                self.build.utility_slots = active;
                self.build.inactive_utility_slots = inactive;
            }
        }
    }

    /// Commit the edit only if calculating and rendering the updated build succeeds.
    /// A failed calculation restores every piece of session state the patch touched.
    pub fn apply_patch<T, E>(
        &mut self,
        patch: BuildPatch,
        localize: impl Fn(&str) -> String,
        calculate: impl FnOnce(&Build) -> Result<T, E>,
    ) -> Result<T, E> {
        let snapshot = (
            self.build.clone(),
            self.overrides.clone(),
            self.weapon_swap.clone(),
        );
        self.mutate(&patch, localize);
        let result = calculate(&self.build);
        if result.is_err() {
            self.build = snapshot.0;
            self.overrides = snapshot.1;
            self.weapon_swap = snapshot.2;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_item() -> Item {
        pobr_rules::ingest::item_text::parse_pob_xml_item(
            "Rarity: RARE\nTest Ring\nSapphire Ring\nImplicits: 0\n+50 to maximum Life",
        )
        .unwrap()
    }

    fn session(inputs: impl Into<BTreeMap<String, ConfigInputValue>>) -> BuildSession {
        BuildSession::new(
            Build::new(),
            ConfigOverrides {
                inputs: inputs.into(),
                custom_modifier_blocks: None,
            },
            BuildBaseline {
                character: CharacterIdentity::default(),
                main_socket_group: None,
                allocation_drives_other_set_nodes: false,
            },
            None,
            Vec::new(),
            str::to_owned,
        )
    }

    #[test]
    fn failed_calculation_restores_the_config_and_override() {
        let key = "conditionMoving";
        let mut session = session([(key.to_owned(), ConfigInputValue::Bool(true))]);
        let inputs = |build: &Build| build.config.raw_inputs.values.clone();
        let prior = inputs(session.build());
        let deleted = BuildPatch::ConfigInput {
            key: key.to_owned(),
            value: None,
        };
        assert_eq!(
            session.apply_patch(deleted, str::to_owned, |build| {
                assert!(!inputs(build).contains_key(key));
                Err::<(), _>("calculation failed")
            }),
            Err("calculation failed")
        );
        assert_eq!(inputs(session.build()), prior);
        // Force a new projection to verify the override was rolled back as well.
        let next = BuildPatch::ConfigInput {
            key: "anotherKey".to_owned(),
            value: None,
        };
        assert_eq!(
            session.apply_patch(next, str::to_owned, |build| Ok::<_, ()>(inputs(build))),
            Ok(prior)
        );
    }

    #[test]
    fn failed_tree_edit_restores_nodes_weapon_set_nodes_and_jewels() {
        let mut session = session([]);
        session.build.tree.allocated_nodes = vec![NodeId(10), NodeId(20)];
        session
            .build
            .inactive_weapon_set_nodes
            .insert(WeaponSet::Second, vec![NodeId(10), NodeId(30)]);
        session
            .build
            .inactive_weapon_set_nodes
            .insert(WeaponSet::Third, vec![NodeId(10)]);
        session.weapon_swap = Some((WeaponSet::First, [vec![20], vec![30], vec![]]));
        let jewel = test_item();
        session.tree_jewels = vec![
            TreeJewelRecord {
                socket_node: 10,
                item: jewel.clone(),
                radius: None,
            },
            TreeJewelRecord {
                socket_node: 40,
                item: jewel.clone(),
                radius: None,
            },
        ];
        session.build.jewels = vec![(JewelSocket::Node(10), jewel.clone())];
        session.build.granted_socket_jewels = vec![(40, jewel.clone(), None)];
        let prior_jewels = session.build.jewels.len();
        let prior_granted = session.build.granted_socket_jewels.len();
        let prior_other = session.build.inactive_weapon_set_nodes.clone();
        let patch = BuildPatch::Tree {
            // Drop node 10 (its socket jewel deactivates) and pick up 40 (its jewel activates).
            allocated_nodes: Some(vec![NodeId(30), NodeId(40)]),
            attribute_choices: None,
        };
        assert_eq!(
            session.apply_patch(patch, str::to_owned, |build| {
                assert_eq!(build.jewels.len(), 1);
                assert!(matches!(build.jewels[0].0, JewelSocket::Node(40)));
                assert_eq!(build.granted_socket_jewels.len(), 1);
                assert_eq!(build.granted_socket_jewels[0].0, 10);
                // Set 1 exclusive node 20 leaves; set 2 exclusive node 30 stays in.
                assert_eq!(
                    build.inactive_weapon_set_nodes.get(&WeaponSet::Second),
                    Some(&vec![NodeId(30), NodeId(40)])
                );
                Err::<(), _>("calculation failed")
            }),
            Err("calculation failed")
        );
        assert_eq!(
            session.build.tree.allocated_nodes,
            vec![NodeId(10), NodeId(20)]
        );
        assert_eq!(session.build.inactive_weapon_set_nodes, prior_other);
        assert_eq!(session.build.jewels.len(), prior_jewels);
        assert_eq!(session.build.granted_socket_jewels.len(), prior_granted);
    }

    #[test]
    fn character_and_main_skill_clear_restore_the_imported_baseline() {
        let mut session = session([]);
        session.baseline = BuildBaseline {
            character: CharacterIdentity {
                level: 70,
                class_name: "Witch".into(),
                ascendancy_name: "Infernalist".into(),
            },
            main_socket_group: Some(2),
            allocation_drives_other_set_nodes: false,
        };
        session.build.character = session.baseline.character.clone();
        session.build.main_socket_group = Some(2);
        let promote = BuildPatch::Character {
            level: Some(Some(90)),
            class_name: None,
            ascendancy_name: None,
        };
        session
            .apply_patch(promote, str::to_owned, |build| {
                assert_eq!(build.character.level, 90);
                assert_eq!(build.character.class_name, "Witch");
                assert_eq!(build.character.ascendancy_name, "Infernalist");
                Ok::<_, ()>(())
            })
            .unwrap();
        let reascend = BuildPatch::Character {
            level: None,
            class_name: None,
            ascendancy_name: Some(Some("Blood Mage".into())),
        };
        session
            .apply_patch(reascend, str::to_owned, |build| {
                assert_eq!(build.character.level, 90);
                assert_eq!(build.character.class_name, "Witch");
                assert_eq!(build.character.ascendancy_name, "Blood Mage");
                Ok::<_, ()>(())
            })
            .unwrap();
        let noop = BuildPatch::Character {
            level: None,
            class_name: None,
            ascendancy_name: None,
        };
        session
            .apply_patch(noop, str::to_owned, |build| {
                assert_eq!(build.character.level, 90);
                assert_eq!(build.character.ascendancy_name, "Blood Mage");
                Ok::<_, ()>(())
            })
            .unwrap();
        let clear = BuildPatch::Character {
            level: Some(None),
            class_name: Some(None),
            ascendancy_name: Some(None),
        };
        session
            .apply_patch(clear, str::to_owned, |build| {
                assert_eq!(build.character.level, 70);
                assert_eq!(build.character.class_name, "Witch");
                assert_eq!(build.character.ascendancy_name, "Infernalist");
                Ok::<_, ()>(())
            })
            .unwrap();
        let select = BuildPatch::Skills {
            socket_groups: None,
            main_socket_group: Some(Some(1)),
        };
        session
            .apply_patch(select, str::to_owned, |build| {
                assert_eq!(build.main_socket_group, Some(1));
                Ok::<_, ()>(())
            })
            .unwrap();
        let restore = BuildPatch::Skills {
            socket_groups: None,
            main_socket_group: Some(None),
        };
        session
            .apply_patch(restore, str::to_owned, |build| {
                assert_eq!(build.main_socket_group, Some(2));
                Ok::<_, ()>(())
            })
            .unwrap();
    }

    #[test]
    fn flask_active_repartitions_in_input_order_without_touching_items() {
        let mut session = session([]);
        let flask = |name: &str| (name.to_owned(), test_item());
        session.build.utility_slots = vec![flask("Flask 1"), flask("Charm 1")];
        session.build.inactive_utility_slots = vec![flask("Flask 2")];
        let patch = BuildPatch::FlaskActive(vec![
            ("Flask 1".into(), false),
            ("Flask 2".into(), true),
            ("Charm 1".into(), true),
        ]);
        session
            .apply_patch(patch, str::to_owned, |build| {
                let active: Vec<_> = build
                    .utility_slots
                    .iter()
                    .map(|(slot, _)| slot.as_str())
                    .collect();
                assert_eq!(active, ["Flask 2", "Charm 1"]);
                let inactive: Vec<_> = build
                    .inactive_utility_slots
                    .iter()
                    .map(|(slot, _)| slot.as_str())
                    .collect();
                assert_eq!(inactive, ["Flask 1"]);
                Ok::<_, ()>(())
            })
            .unwrap();
    }

    #[test]
    fn weapon_swap_rekeys_omitted_positional_slots_onto_new_others() {
        let weapon = |life: u32| {
            pobr_rules::ingest::item_text::parse_pob_xml_item(&format!(
                "Rarity: RARE\nBow {life}\nCrude Bow\nImplicits: 0\n+{life} to maximum Life"
            ))
            .unwrap()
        };
        let bow1 = weapon(10);
        let bow2 = weapon(20);
        let bow3 = weapon(30);
        let mod_text = |item: Option<&Item>| item.map(|it| it.modifier_texts.clone());

        let mut session = session([]);
        session.build.weapon_set = WeaponSet::First;
        session
            .build
            .items
            .insert(EquipmentSlot::Weapon1, bow1.clone());
        session
            .build
            .set_inactive_weapon(WeaponSet::Second, EquipmentSlot::Weapon1, bow2.clone());
        session
            .build
            .set_inactive_weapon(WeaponSet::Third, EquipmentSlot::Weapon1, bow3.clone());
        session.weapon_swap = Some((WeaponSet::First, [vec![], vec![], vec![]]));

        // Switching 1 -> 2 with `alternate` and `third` omitted re-keys the positional
        // `alternate_items` (`bow2`) from Second to First and keeps `third_items` (`bow3`)
        // on Third, matching `CalculateBuildRequest::weapon_swap`.
        let to_second = BuildPatch::Equipment {
            active: None,
            alternate: None,
            third: None,
            weapon_set: Some(WeaponSet::Second),
            exclusive_nodes: None,
            third_exclusive_nodes: None,
            allocated_nodes: None,
            attribute_choices: None,
        };
        session
            .apply_patch(to_second, str::to_owned, |build| {
                assert_eq!(build.weapon_set, WeaponSet::Second);
                assert!(!build.inactive_weapons.contains_key(&WeaponSet::Second));
                assert_eq!(
                    mod_text(
                        build
                            .inactive_weapons
                            .get(&WeaponSet::First)
                            .and_then(|m| m.get(&EquipmentSlot::Weapon1)),
                    ),
                    Some(bow2.modifier_texts.clone())
                );
                assert_eq!(
                    mod_text(
                        build
                            .inactive_weapons
                            .get(&WeaponSet::Third)
                            .and_then(|m| m.get(&EquipmentSlot::Weapon1)),
                    ),
                    Some(bow3.modifier_texts.clone())
                );
                Ok::<_, ()>(())
            })
            .unwrap();
    }
}
