//! The one registry of `_meta.schema` IDs written by `pobr-pack` converters.
//!
//! IDs follow the contract crate's convention, `<name>/v<n>` (as in
//! `pobr_data::catalog::BUFF_DEFINITIONS_SCHEMA = "buff_definitions/v1"`).
//! Spellings are kept verbatim as published (including the hyphenated
//! `monster-resistances/v1`, `monster-scaling/v1`, `totem-varieties/v1`, and
//! `passive-jewels/v1`).

pub(crate) const BASE_ITEM_OVERRIDES: &str = "base_item_overrides/v1";
pub(crate) const STAT_DESCRIPTIONS: &str = "stat_descriptions/v1";
pub(crate) const ITEM_GRANTED_SKILLS: &str = "item_granted_skills/v1";
pub(crate) const GEM_QUALITY_STATS: &str = "gem_quality_stats/v1";
pub(crate) const STAT_SET_LABELS: &str = "stat_set_labels/v1";
pub(crate) const GEM_EFFECTS: &str = "gem_effects/v1";
pub(crate) const MONSTER_RESISTANCES: &str = "monster-resistances/v1";
pub(crate) const TOTEM_VARIETIES: &str = "totem-varieties/v1";
pub(crate) const MONSTER_SCALING: &str = "monster-scaling/v1";
pub(crate) const SKILL_OVERRIDES: &str = "skill_overrides/v1";
pub(crate) const MINIONS: &str = "minions/v1";
pub(crate) const SPECTRES: &str = "spectres/v1";
pub(crate) const GRANTED_EFFECT_MINIONS: &str = "granted_effect_minions/v1";
/// `overlay/passive_jewel_slots.json` declares this spelling.
pub(crate) const PASSIVE_JEWEL_SLOTS: &str = "passive_jewel_slots/v1";
/// `overlay/passive_jewels.json` declares this spelling.
pub(crate) const PASSIVE_JEWELS: &str = "passive-jewels/v1";
/// `overlay/uniques.json` declares this spelling.
pub(crate) const UNIQUES: &str = "uniques/v1";

#[cfg(test)]
mod tests {
    use super::*;

    /// Converters write `_meta.schema` from these constants, so a member ID can
    /// only change together with the published contract declaration.
    #[test]
    fn ids_match_the_published_member_declarations() {
        for (id, published) in [
            (BASE_ITEM_OVERRIDES, "base_item_overrides/v1"),
            (STAT_DESCRIPTIONS, "stat_descriptions/v1"),
            (ITEM_GRANTED_SKILLS, "item_granted_skills/v1"),
            (GEM_QUALITY_STATS, "gem_quality_stats/v1"),
            (STAT_SET_LABELS, "stat_set_labels/v1"),
            (GEM_EFFECTS, "gem_effects/v1"),
            (MONSTER_RESISTANCES, "monster-resistances/v1"),
            (TOTEM_VARIETIES, "totem-varieties/v1"),
            (MONSTER_SCALING, "monster-scaling/v1"),
            (SKILL_OVERRIDES, "skill_overrides/v1"),
            (MINIONS, "minions/v1"),
            (SPECTRES, "spectres/v1"),
            (GRANTED_EFFECT_MINIONS, "granted_effect_minions/v1"),
            (PASSIVE_JEWEL_SLOTS, "passive_jewel_slots/v1"),
            (PASSIVE_JEWELS, "passive-jewels/v1"),
            (UNIQUES, "uniques/v1"),
        ] {
            assert_eq!(id, published);
        }
    }
}
