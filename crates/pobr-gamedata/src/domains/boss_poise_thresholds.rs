//! Game-sourced boss poise percentages (`overlay/boss_poise_thresholds.json`).

use pobr_data::catalog::boss_poise_thresholds::BossPoiseThresholdsDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads boss poise thresholds from the version's `overlay/` layer only.
    pub fn boss_poise_thresholds(&self) -> Result<BossPoiseThresholdsDef, LoadError> {
        self.load_json_at(self.overlay_path("boss_poise_thresholds.json"))
    }
}
