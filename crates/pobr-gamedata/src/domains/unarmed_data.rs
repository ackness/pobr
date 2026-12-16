//! `base/unarmed_data.json` loader (per-class unarmed weapon base, projected
//! by `tools/pobr-pack` from `Characters` and `Character.ot`
//! `unarmed_base_critical_strike_chance`, plus the explicit legacy `Scion`
//! policy entry).

use pobr_data::catalog::unarmed_data::UnarmedWeaponDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads the per-class unarmed weapon base (`Characters` rows in source
    /// order followed by explicit legacy import fallbacks).
    pub fn unarmed_data(&self) -> Result<Vec<UnarmedWeaponDef>, LoadError> {
        self.load_domain("unarmed_data.json")
    }
}
