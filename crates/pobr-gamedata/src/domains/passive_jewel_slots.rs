//! Game-sourced jewel socket slots (`overlay/passive_jewel_slots.json`).

use pobr_data::catalog::passive_jewel_slots::PassiveJewelSlotsDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads passive jewel slot mappings from the version's `overlay/` layer only.
    pub fn passive_jewel_slots(&self) -> Result<PassiveJewelSlotsDef, LoadError> {
        self.load_json_at(self.overlay_path("passive_jewel_slots.json"))
    }
}
