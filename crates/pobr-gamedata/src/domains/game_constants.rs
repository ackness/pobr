//! `base/game_constants.json` loader — the three global constant sections
//! character/monster/game, schema in
//! [`pobr_data::catalog::game_constants`].
//!
//! Assembled by `tools/pobr-pack` from target `GameConstants` and
//! `Metadata/Characters/Character.ot` bindings layered over PoBR-owned defaults
//! in `rules/policies/runtime-constants.json`.

use pobr_data::catalog::game_constants::GameConstantsDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads the global game constants table (via the `base/`-first,
    /// version-root-fallback domain location).
    pub fn game_constants(&self) -> Result<GameConstantsDef, LoadError> {
        self.load_domain("game_constants.json")
    }
}
