//! `overlay/totem_varieties.json` loader: the monster each totem skill
//! places, schema in [`pobr_data::catalog::totem_varieties`].

use pobr_data::catalog::totem_varieties::TotemVarietiesDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads totem varieties from the version's `overlay/` layer only.
    pub fn totem_varieties(&self) -> Result<TotemVarietiesDef, LoadError> {
        self.load_json_at(self.overlay_path("totem_varieties.json"))
    }
}
