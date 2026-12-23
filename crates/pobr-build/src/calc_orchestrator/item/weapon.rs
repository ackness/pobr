//! Weapon source assembly and compatibility exports for weapon text readers.

use crate::build::Build;
use crate::build_data::{BuildData, ResolvedSkillLevel};
use pobr_item::local::item_accuracy_rating;

pub(crate) use pobr_item::local::{
    clean_item_text, is_weapon_local_mod, parse_bare_added_damage, parse_weapon_local_crit,
    weapon_mod_texts,
};

#[allow(unused_imports)] // Compatibility with the former weapon text helper path.
pub(crate) use pobr_item::local::parse_adds_with_suffix;

/// An attack skill's weapon base contribution: physical hit damage (quality already
/// applied) + attack rate + crit chance. Re-exported from `pobr-core::skill_env`.
pub(crate) use pobr_rules::skill_env::WeaponContribution;

/// Resolves the main weapon's (Weapon1) base contribution to an **attack skill**,
/// mirroring PoB2's `CalcSetup.lua` weaponData assembly. Returns `None` for a spell
/// skill / no weapon equipped / unknown base (spells don't use weapon damage).
///
/// - Physical damage = base `DamageMin/Max` × `(1 + quality/100)` (quality only affects
///   physical, matching PoB semantics);
/// - Attack rate = `1000 / speed_ms`; crit chance = `crit_chance / 100` (`.dat` raw value ×100).
///
/// Slice boundary: local mods (the weapon's own "increased % physical / flat added")
/// don't yet apply to the weapon base individually — this currently only establishes the
/// **bare-item base** semantics (roadmap chain A #1 acceptance: bare-item attack build
/// DPS aligned); local vs. global mod separation is a later slice.
pub(crate) fn weapon_contribution(
    build: &Build,
    data: &BuildData,
    main_skill_id: &str,
    skill: &ResolvedSkillLevel,
) -> Option<WeaponContribution> {
    pobr_rules::skill_env::weapon_contribution(
        build,
        data,
        &build.character.class_name,
        main_skill_id,
        skill,
    )
}

/// Dual-wielding off-hand (Weapon2) weapon source (matching vendor
/// `CalcOffence.lua:2369-2449`'s weapon2Attack pass source assembly). Produced when
/// all of the following hold:
///
/// - The main skill is a **weapon attack** (not a spell, not a non-weapon attack like
///   Shield Wall — the latter's off-hand source is assembled separately by
///   [`non_weapon_attack_contribution`]);
/// - Both weapons can be held in one hand, including the Giant's Blood
///   candidate. The final source flag settles that candidate after injection;
/// - Shield/quiver/focus bases never supply a second weapon.
///
/// Slice notes (TODO(parity), a known vendor behavior difference):
/// - vendor also trims this pass by the skill's weapon restrictions (a `weaponTypes`
///   allowlist); PoBR doesn't model weapon restrictions, and approximates it as
///   "dual wielding always produces one";
pub(crate) fn dual_wield_off_hand_contribution(
    build: &Build,
    data: &BuildData,
    main_effect: Option<&pobr_data::catalog::GrantedEffectDef>,
) -> Option<WeaponContribution> {
    pobr_rules::skill_env::dual_wield_off_hand_contribution_with_giants_blood(
        build,
        data,
        main_effect,
        true,
    )
}

/// The Accuracy Rating on each equipped weapon, as `AccuracyOn<slot>`: what
/// "N% of the Accuracy Rating on the Weapon" scales by.
pub(crate) fn weapon_accuracy_multipliers(build: &crate::Build) -> Vec<(String, f64)> {
    use pobr_data::item::EquipmentSlot;
    [EquipmentSlot::Weapon1, EquipmentSlot::Weapon2]
        .into_iter()
        .filter_map(|slot| {
            let rating = item_accuracy_rating(build.items.get(&slot)?);
            Some((format!("AccuracyOn{}", slot.id()), rating))
        })
        .collect()
}

/// Local attack damage ranges on each equipped weapon, as
/// `Weapon<Type><Min|Max>On<slot>`: what "Rallies for N% of Weapon Damage"
/// scales by so allies in Presence receive flat added attack damage equal to
/// `N%` of the granting weapon's local damage.
pub(crate) fn weapon_damage_multipliers(
    build: &crate::Build,
    data: &BuildData,
) -> Vec<(String, f64)> {
    use pobr_data::item::EquipmentSlot;
    use pobr_data::prelude::DamageType;
    let mut out = Vec::new();
    for slot in [EquipmentSlot::Weapon1, EquipmentSlot::Weapon2] {
        let Some(item) = build.items.get(&slot) else {
            continue;
        };
        let Some(contrib) = pobr_rules::skill_env::weapon_item_contribution(item, data) else {
            continue;
        };
        let slot_id = slot.id();
        let mut by_type = [
            ("Physical", contrib.phys_min, contrib.phys_max),
            ("Fire", 0.0, 0.0),
            ("Cold", 0.0, 0.0),
            ("Lightning", 0.0, 0.0),
            ("Chaos", 0.0, 0.0),
        ];
        for (kind, min, max) in pobr_rules::skill_env::copied_weapon_damage(item, data) {
            let idx = match kind {
                DamageType::Physical => 0,
                DamageType::Fire => 1,
                DamageType::Cold => 2,
                DamageType::Lightning => 3,
                DamageType::Chaos => 4,
            };
            by_type[idx].1 += min;
            by_type[idx].2 += max;
        }
        for (label, min, max) in by_type {
            out.push((format!("Weapon{label}MinOn{slot_id}"), min));
            out.push((format!("Weapon{label}MaxOn{slot_id}"), max));
        }
    }
    out
}
