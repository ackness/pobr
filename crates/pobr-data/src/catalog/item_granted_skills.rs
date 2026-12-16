//! Rules for the skills that items grant (`overlay/item_granted_skills.json`).
//!
//! Projected by `tools/pobr-pack` from target `ItemInherentSkills.NoReservation`
//! (`reservation_free_bases`) and `ModGrantedSkills` + `SkillGems` +
//! `GemEffects` + `GrantedEffects` + `ActiveSkills` (`variants`), paired with
//! the evergreen unique-item curation policy in `rules/policies/item-granted-skills.json`.

use serde::{Deserialize, Serialize};

/// Top level of `overlay/item_granted_skills.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemGrantedSkillsDef {
    /// Names of the base items whose granted skills reserve nothing.
    #[serde(default)]
    pub reservation_free_bases: Vec<String>,
    /// Item-specific effects whose display names also name ordinary gems.
    #[serde(default)]
    pub variants: Vec<ItemGrantedSkillVariant>,
}

/// A game `ModGrantedSkills → SkillGems → GemEffects` attachment, with the
/// ordinary effect ID used for this item skill by older character exporters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemGrantedSkillVariant {
    pub item_name: String,
    pub base_names: Vec<String>,
    pub skill_name: String,
    pub granted_effect_id: String,
    pub exported_effect_id: String,
    /// Stable `Mods.Id` establishing the native effect, retained for audits.
    pub game_mod_id: String,
}
