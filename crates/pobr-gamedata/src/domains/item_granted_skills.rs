//! `overlay/item_granted_skills.json` loader: the rules for the skills that
//! items grant, schema in [`pobr_data::catalog::item_granted_skills`].

use pobr_data::catalog::item_granted_skills::ItemGrantedSkillsDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads the rules for item-granted skills from the version's `overlay/`
    /// layer only. Errors when the version layer lacks the file; what a data
    /// pack without it means is the consumer's call.
    pub fn item_granted_skills(&self) -> Result<ItemGrantedSkillsDef, LoadError> {
        self.load_json_at(self.overlay_path("item_granted_skills.json"))
    }
}
