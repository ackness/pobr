//! Pure trait boundary for expanding built-in buff definitions (`BuffDef`)
//! during calculation finalization and minion passes.
//!
//! Implementations live in `pobr-rules` (backed by `HandlerRegistry` and the
//! template DSL interpreter), keeping `pobr-calc` completely free of rule
//! interpreters and handler tables.

use std::fmt;

use pobr_data::catalog::buffs::BuffDef;

use crate::{CalcConfig, ModDb, Modifier};

/// Expanded modifiers, conditions, and multiplier increments produced by a
/// [`MiscBuffExpander`] pass for one actor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MiscBuffExpansion {
    pub mods: Vec<Modifier>,
    pub conditions_set: Vec<String>,
    pub multipliers: Vec<(String, f64)>,
    pub enemy_mods: Vec<Modifier>,
}

/// Pluggable built-in buff expander invoked by `env_finalize` and `perform`.
pub trait MiscBuffExpander: fmt::Debug + Send + Sync {
    fn expand_misc_buffs(
        &self,
        db: &ModDb,
        enemy_db: Option<&ModDb>,
        cfg: &CalcConfig,
        definitions: &[BuffDef],
    ) -> MiscBuffExpansion;

    fn expand_single_buff(
        &self,
        db: &ModDb,
        enemy_db: Option<&ModDb>,
        cfg: &CalcConfig,
        definition: &BuffDef,
    ) -> MiscBuffExpansion {
        self.expand_misc_buffs(db, enemy_db, cfg, std::slice::from_ref(definition))
    }
}
