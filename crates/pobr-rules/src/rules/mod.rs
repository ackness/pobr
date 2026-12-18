//! The data interpreter layer (rules) — a pure-function layer that
//! translates ingested JSON rule tables into modifiers/calc switches.
//!
//! This is the "new rules/ data interpreter layer": PoB2's hand-curated
//! logic (specialModList / ConfigOptions etc.) is split into "restricted
//! template DSL, with exceptions routed through handler_id" — entries
//! expressible with placeholder templates live as `overlay/*.json` data;
//! the small minority carrying real logic (conditional branching /
//! cross-domain reads) record only a stable `handler_id` in the data, and
//! this layer's [`registry::HandlerRegistry`] decides what to run on the
//! Rust side.
//!
//! This layer stays pure-function and zero-I/O: data is loaded by
//! pobr-gamedata and injected by pobr-build. The handler registry skeleton
//! has landed; so has [`keystone_registry`] (the defensive keystone switch
//! snapshot); config_interpreter / stat_map_engine / buff_expander /
//! special_mod and other interpreters land in later phases.

pub use pobr_calc::calc::archon;
pub mod buff_expander;
pub mod config_interpreter;
pub mod handlers;
pub use pobr_calc::calc::keystones as keystone_registry;
pub mod passive_stats;
pub mod registry;
pub mod skill_stats;
pub mod skill_type_expr;
pub mod special_mod;
pub mod spell_hits;
pub mod stat_map_engine;
pub mod umbral_souls;
pub mod value_expr;

pub use handlers::register_special_handlers;
pub use keystone_registry::DefenceKeystones;
pub use registry::{
    DuplicateHandlerError, Handler, HandlerCtx, HandlerOutcome, HandlerRegistry, MainSkillCtx,
};
pub use special_mod::{
    SpecialCompileError, SpecialMatch, SpecialModRules, flag_name_is_mappable,
    keyword_flag_name_is_mappable, tag_is_mappable,
};

use pobr_data::modifier::ModFlags;

/// The five core damage-mode/source `ModFlags` supported across config options,
/// buff expansion, and skill stat maps (`Attack | Spell | Melee | Projectile | Area`).
pub(crate) const CORE_MOD_FLAGS: ModFlags = ModFlags::ATTACK
    .union(ModFlags::SPELL)
    .union(ModFlags::MELEE)
    .union(ModFlags::PROJECTILE)
    .union(ModFlags::AREA);

/// Maps a canonical `ModFlag` name to its bit when it belongs to `allowed`.
pub(crate) fn mod_flag_bit(name: &str, allowed: ModFlags) -> Option<ModFlags> {
    ModFlags::from_name(name).filter(|bit| bit.is_subset_of(allowed))
}

/// Maps a `ModFlag` name in the closed 5-bit core subset (`Attack`, `Spell`,
/// `Melee`, `Projectile`, `Area`) used by `config_interpreter` and `buff_expander`.
pub(crate) fn core_mod_flag_bit(name: &str) -> Option<ModFlags> {
    mod_flag_bit(name, CORE_MOD_FLAGS)
}

/// Maps a `ModFlag` name for rule/parser tables (`mod_parser`, `special_mod`):
/// every canonical single-bit `ModFlag` except the compound `MeleeHit` bit.
pub(crate) fn rule_mod_flag_bit(name: &str) -> Option<ModFlags> {
    ModFlags::from_name(name).filter(|bit| *bit != ModFlags::MELEE_HIT)
}

#[cfg(test)]
mod mod_flag_tests {
    use super::*;

    #[test]
    fn shared_mod_flag_helpers_preserve_call_site_subsets() {
        for (name, expected) in [
            ("Attack", ModFlags::ATTACK),
            ("Spell", ModFlags::SPELL),
            ("Melee", ModFlags::MELEE),
            ("Projectile", ModFlags::PROJECTILE),
            ("Area", ModFlags::AREA),
        ] {
            assert_eq!(core_mod_flag_bit(name), Some(expected));
            assert_eq!(rule_mod_flag_bit(name), Some(expected));
        }

        // Config/buff core subset intentionally rejects non-core flags.
        for non_core in [
            "Hit",
            "Dot",
            "Cast",
            "Thorns",
            "Ailment",
            "Weapon",
            "Weapon1H",
            "Weapon2H",
            "WeaponMelee",
            "WeaponRanged",
            "Sword",
            "Bow",
            "MeleeHit",
            "Unknown",
        ] {
            assert_eq!(core_mod_flag_bit(non_core), None, "core rejects {non_core}");
        }

        // Rule/parser subset accepts all non-MeleeHit canonical flags including weapon categories & types.
        for (name, expected) in [
            ("Hit", ModFlags::HIT),
            ("Dot", ModFlags::DOT),
            ("Cast", ModFlags::CAST),
            ("Thorns", ModFlags::THORNS),
            ("Ailment", ModFlags::AILMENT),
            ("Weapon", ModFlags::WEAPON),
            ("Weapon1H", ModFlags::WEAPON_1H),
            ("Weapon2H", ModFlags::WEAPON_2H),
            ("WeaponMelee", ModFlags::WEAPON_MELEE),
            ("WeaponRanged", ModFlags::WEAPON_RANGED),
            ("Sword", ModFlags::SWORD),
            ("Crossbow", ModFlags::CROSSBOW),
        ] {
            assert_eq!(
                rule_mod_flag_bit(name),
                Some(expected),
                "rule accepts {name}"
            );
        }
        assert_eq!(rule_mod_flag_bit("MeleeHit"), None);
        assert_eq!(rule_mod_flag_bit("Unknown"), None);
    }
}
