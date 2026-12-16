//! `base/weapon_types.json` loader (weapon type → one_hand/melee/flag/label,
//! projected by `tools/pobr-pack` from `WeaponClasses`, `WieldableClasses`,
//! `ItemClasses`, and `rules/policies/weapon-types.json`).
//!
//! Located via the `base/`-first, version-root-fallback domain location
//! (see [`crate::paths`]); no i18n sidecar (`label` is PoB's English
//! display alias, localized at the display boundary).

use pobr_data::catalog::weapon_types::WeaponTypeDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads the weapon type table (sorted by `id`, diff-friendly; `None`
    /// = the unarmed entry).
    pub fn weapon_types(&self) -> Result<Vec<WeaponTypeDef>, LoadError> {
        self.load_json_at(self.domain_path("weapon_types.json"))
    }
}
