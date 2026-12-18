use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct NodeId(pub u32);

/// Which effect the player picked on a mastery node.
///
/// A mastery node offers several effects and the player takes one. This is the
/// `<MasteryEffect skill="N" effect="M">` element of a PoB2 build code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MasterySelection {
    /// The chosen mod line, verbatim English. Matches one entry of the node's
    /// `PassiveNodeDef::stats`, and is handed to `pobr-core::mod_parser`.
    pub effect_text: String,
}

/// Which attribute the player picked on a `+5 to any Attribute` node.
///
/// Round-trips through `<Overrides><AttributeOverride strNodes/dexNodes/intNodes>`
/// in the build code (`PassiveSpec.lua::SwitchAttributeNode`). An unpicked node
/// grants nothing at all — PoB2's ModParser turns `+N to any attribute` into an
/// empty mod.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS))]
pub enum AttributeChoice {
    #[cfg_attr(feature = "ts-rs", ts(rename = "str"))]
    Strength,
    #[cfg_attr(feature = "ts-rs", ts(rename = "dex"))]
    Dexterity,
    #[cfg_attr(feature = "ts-rs", ts(rename = "int"))]
    Intelligence,
}

impl AttributeChoice {
    /// The planner / JSON contract's lowercase id.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Strength => "str",
            Self::Dexterity => "dex",
            Self::Intelligence => "int",
        }
    }
}

/// Everything the player has chosen on the passive tree.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassiveTreeSpec {
    pub allocated_nodes: Vec<NodeId>,
    /// Effect picked on each allocated mastery node. A mastery node missing
    /// from this map contributes nothing — picking is what unlocks it.
    pub mastery_effects: BTreeMap<NodeId, MasterySelection>,
    /// Attribute picked on each `+5 to any Attribute` node. Same rule: a node
    /// missing from the map grants nothing.
    pub attribute_overrides: BTreeMap<NodeId, AttributeChoice>,
    /// Alternate effect selected for a node, including nodes not currently allocated.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variant_overrides: BTreeMap<NodeId, u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passive_tree_spec_maps_iterate_and_serialize_deterministically_by_node_id() {
        let mut rev = PassiveTreeSpec::default();
        for &(id, choice, effect) in &[
            (60287, AttributeChoice::Intelligence, 37397),
            (200, AttributeChoice::Strength, 7),
            (1500, AttributeChoice::Dexterity, 42),
        ] {
            rev.mastery_effects.insert(
                NodeId(id),
                MasterySelection {
                    effect_text: format!("effect {id}"),
                },
            );
            rev.attribute_overrides.insert(NodeId(id), choice);
            rev.variant_overrides.insert(NodeId(id), effect);
        }

        let mut fwd = PassiveTreeSpec::default();
        for &(id, choice, effect) in &[
            (200, AttributeChoice::Strength, 7),
            (1500, AttributeChoice::Dexterity, 42),
            (60287, AttributeChoice::Intelligence, 37397),
        ] {
            fwd.mastery_effects.insert(
                NodeId(id),
                MasterySelection {
                    effect_text: format!("effect {id}"),
                },
            );
            fwd.attribute_overrides.insert(NodeId(id), choice);
            fwd.variant_overrides.insert(NodeId(id), effect);
        }

        let expected_keys = vec![NodeId(200), NodeId(1500), NodeId(60287)];
        assert_eq!(
            rev.mastery_effects.keys().copied().collect::<Vec<_>>(),
            expected_keys
        );
        assert_eq!(
            rev.attribute_overrides.keys().copied().collect::<Vec<_>>(),
            expected_keys
        );
        assert_eq!(
            rev.variant_overrides.keys().copied().collect::<Vec<_>>(),
            expected_keys
        );
        assert_eq!(
            serde_json::to_string(&rev).unwrap(),
            serde_json::to_string(&fwd).unwrap()
        );
    }
}
