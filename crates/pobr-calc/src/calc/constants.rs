//! Pure string constants and utility-item classification shared between the
//! calculation kernel and the rules/ingest layer.

use pobr_data::prelude::*;

/// Flag name for `all_damage_gained_as_cold_instead`.
pub const GAINS_ONLY_COLD: &str = "DamageGainIsOnlyCold";

/// Game stat ID marking a commandable minion skill (`is_commandable_skill`).
pub const COMMAND_SKILL_STAT: &str = "is_commandable_skill";

/// Condition set when a minion uses a commandable skill.
pub const COMMAND_SKILL: &str = "CommandableSkill";

/// Condition set when the character has Sorcery Ward active.
pub const SORCERY_WARD: &str = "SorceryWard";

/// Condition set when Ceremonial Ablution is active.
pub const CEREMONIAL_ABLUTION: &str = "CeremonialAblution";

// Keep Sorcery Ward separate from other Aegis sources so only it is capped.
pub const SORCERY_WARD_AEGIS: &str = "SorceryWardAegisValue";
pub const SORCERY_WARD_ELEMENTAL_AEGIS: &str = "SorceryWardElementalAegisValue";

/// Modifier name for banner Elemental Exposure per 1000 Armour.
pub const ELEMENTAL_EXPOSURE_PER_1000_ARMOUR: &str = "BannerElementalExposurePer1000Armour";

/// Source ID for campaign resistance penalty modifiers.
pub const RESISTANCE_PENALTY_SOURCE: &str = "campaign.resistance_penalty";

/// The List mod name for an active flask's modifier payload.
pub const FLASK_BUFF_LIST_NAME: &str = "FlaskBuff";

/// Unselected flask payloads, considered only by an explicit constant-effect rule.
pub const INACTIVE_FLASK_BUFF_LIST_NAME: &str = "InactiveFlaskBuff";

/// The List mod name for a charm's modifier payload.
pub const CHARM_BUFF_LIST_NAME: &str = "CharmBuff";

/// The name of the local effect-increase modifier inside a utility payload.
pub const LOCAL_UTILITY_EFFECT_NAME: &str = "LocalUtilityEffect";

/// Flask / charm classification. PoE2 charms share the `.dat` item_class
/// `UtilityFlask` with flasks, so classification goes by base name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UtilityItemKind {
    Flask,
    Charm,
}

/// Classifies flask/charm by base name.
pub fn classify_utility_item(item: &Item) -> UtilityItemKind {
    if item.base.to_string().contains("Charm") {
        UtilityItemKind::Charm
    } else {
        UtilityItemKind::Flask
    }
}

/// The key of a flask or charm slot (`Flask 1` -> `flask1`).
pub fn flask_charm_slot_key(slot_name: &str) -> String {
    slot_name
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// The source ID under which lines of the flask or charm in `slot_name` are stored.
pub fn flask_charm_source(slot_name: &str) -> SourceId {
    SourceId::new(
        SourceKind::Flask,
        format!("flask.{}", flask_charm_slot_key(slot_name)),
    )
}
