use std::collections::HashMap;

use super::BuildData;
use pobr_data::catalog::PassiveNodeDef;

impl pobr_rules::skill_env::PassiveNodeLookup for BuildData {
    fn passive_node(&self, node_id: u32) -> Option<&PassiveNodeDef> {
        self.passive_nodes.passive_node(node_id)
    }

    fn notable_by_name(&self, name: &str) -> Option<&PassiveNodeDef> {
        self.passive_nodes.notable_by_name(name)
    }
}
