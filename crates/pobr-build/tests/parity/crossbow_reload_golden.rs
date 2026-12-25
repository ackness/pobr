//! Crossbow reload golden fixture: the 18-build corpus has no non-grenade
//! crossbow user (mercenary/ranger explosive-grenade wields a crossbow, but
//! the `Grenade` type doesn't consume ammo — vendor `CalcOffence.lua:1118`
//! exempts it under the same gating; its speed/DPS staying unchanged is
//! already pinned jointly by the deadeye anchor in `golden_regression.rs` and
//! `parity_no_regression`), so this file **constructs** a crossbow-user build
//! with real data and adds it to the golden set:
//!
//! - Weapon = Makeshift Crossbow (`reload_time_ms = 800`, from overlay
//!   `base_item_overrides.json` merged by gamedata — a live check of the
//!   dual-route fallback channel);
//! - Skill = Armour Piercing Rounds (firing effect `ArmourPiercingBoltsPlayer`
//!   `CrossbowSkill` + ammo effect `ArmourPiercingBoltsAmmoPlayer`, magazine
//!   `base_number_of_crossbow_bolts` L1 = 12).
//!
//! Import coverage boundary: an ammo gem's XML `skillId` names the ammo
//! effect. Exact active-effect selection must select the firing effect's ordinal
//! to exercise reload; selecting the ammo effect itself is conservatively rejected
//! by the `CrossbowAmmoSkill` reload gate. This constructed fixture covers the
//! firing calculation, not a real crossbow build's imported selection.

use pobr_build::{
    Build, BuildData, CharacterIdentity, DataOrchestratorOptions, SocketGroup, calculate_with_data,
};
use pobr_calc::calc::MinimalInput;
use pobr_data::item::{EquipmentSlot, Item, ItemBaseId, ItemRarity, RolledDefence};
use pobr_data::monster::EnemyTier;

fn load_build_data() -> &'static BuildData {
    // PoB2 reference values are recaptured for the active data version on every data update.
    super::test_data()
}

fn bare_weapon(base_name: &str) -> Item {
    Item {
        base: ItemBaseId::from(base_name),
        rarity: ItemRarity::Normal,
        quality: 0,
        corrupted: false,
        implicit_texts: vec![],
        modifier_texts: vec![],
        enchant_texts: vec![],
        rolled_defence: RolledDefence::default(),
        socketed: Vec::new(),
        parsed_stats: vec![],
        mod_line_meta: Vec::new(),
    }
}

fn crossbow_build() -> Build {
    Build::new()
        .with_character(CharacterIdentity {
            level: 50,
            class_name: "Mercenary".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("weapon1")
                .with_gem("Metadata/Items/Gem/SkillGemArmourPiercingRounds")
                // Firing effect goes first (main-skill resolution picks the first damage skill); the ammo effect in the same group provides the magazine.
                .with_gem_skill("ArmourPiercingBoltsPlayer", 1)
                .with_gem_skill("ArmourPiercingBoltsAmmoPlayer", 1),
        )
        .set_item(EquipmentSlot::Weapon1, bare_weapon("Makeshift Crossbow"))
}

fn opts() -> DataOrchestratorOptions {
    DataOrchestratorOptions {
        base_input: MinimalInput::default(),
        inject_character_base: true,
        enemy_level: 0,
        enemy_tier: EnemyTier::Pinnacle,
        mode_effective: false,
        extra_modifier_texts: vec![],
        ..Default::default()
    }
}

/// End-to-end: crossbow reload folds into effective rate and DPS (bolt=12, reload=0.8s).
///
/// Expected rate = `B / (B/f + R)`, where `f` is the pre-reload firing rate
/// (`skill_use_time.tooltip_rate`; this fixture has no action speed and
/// doesn't hit the frame cap, so tooltip = the pre-cap rate).
#[test]
fn constructed_crossbow_build_applies_reload_cycle() {
    let data = load_build_data();
    let out = calculate_with_data(&crossbow_build(), &data, &opts()).expect("calculate");

    let sut = out.skill_use_time.expect("skill use time present");
    let firing_rate = sut.tooltip_rate;
    assert!(
        firing_rate > 0.0,
        "a crossbow attack must have a non-zero firing rate: {sut:?}"
    );

    let expected = 12.0 / (12.0 / firing_rate + 0.8);
    assert!(
        (out.effective_action_rate - expected).abs() < 1e-2,
        "reload-cycle average rate: {} vs {expected} (firing_rate={firing_rate})",
        out.effective_action_rate
    );
    assert!(
        out.effective_action_rate < firing_rate,
        "reload must lower the effective rate: {} >= {firing_rate}",
        out.effective_action_rate
    );
    // Panel rate (PoB2's output.Speed rewrite convention) folds by the same
    // factor as DPS, keeping the AverageDamage = dps / action_rate identity.
    assert!(
        (out.action_rate - expected).abs() < 1e-2,
        "the panel rate must be the reload-folded value: {}",
        out.action_rate
    );
    assert!(
        out.dps > 0.0,
        "the crossbow build's DPS should be non-zero: {}",
        out.dps
    );
}

/// The crossbow's own "42% reduced Reload Speed" (the game's
/// `local_reload_speed_+%`, as on The Last Lament) and "19% increased Attack
/// Speed" change the weapon's reload time, 0.8 / (1 - 0.42 + 0.19) = 1.039
/// seconds; neither is a modifier to the character's reload speed.
#[test]
fn the_crossbows_own_reload_and_attack_speed_change_its_reload_time() {
    let data = load_build_data();
    let mut weapon = bare_weapon("Makeshift Crossbow");
    weapon.modifier_texts = vec![
        "42% reduced Reload Speed".to_string(),
        "19% increased Attack Speed".to_string(),
    ];
    let build = crossbow_build().set_item(EquipmentSlot::Weapon1, weapon);
    let out = calculate_with_data(&build, &data, &opts()).expect("calculate");

    let sut = out.skill_use_time.expect("skill use time present");
    let firing_rate = sut.tooltip_rate;
    let reload = 0.8 / (1.0 - 0.42 + 0.19);
    let expected = 12.0 / (12.0 / firing_rate + reload);
    assert!(
        (out.effective_action_rate - expected).abs() < 1e-2,
        "reload-cycle average rate: {} vs {expected} (firing_rate={firing_rate})",
        out.effective_action_rate
    );
}

/// A crossbow weapon with a grenade-type skill (same shape as the
/// deadeye/gemling explosive-grenade corpus builds): the reload gate is
/// exempt — a grenade main skill's output on the same weapon and level isn't
/// folded by reload.
#[test]
fn grenade_on_crossbow_is_exempt_from_reload() {
    let data = load_build_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 50,
            class_name: "Mercenary".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("weapon1")
                .with_gem("Metadata/Items/Gem/SkillGemExplosiveGrenade")
                .with_gem_skill("ExplosiveGrenadePlayer", 1),
        )
        .set_item(EquipmentSlot::Weapon1, bare_weapon("Makeshift Crossbow"));
    let out = calculate_with_data(&build, &data, &opts()).expect("calculate");
    if let Some(sut) = out.skill_use_time {
        assert_eq!(
            out.effective_action_rate, sut.effective_rate,
            "a grenade should not enter the reload model: the effective rate must match the use-time resolution"
        );
    }
}

/// Crossbow firing effects in 1.0.0.1 (e.g. Galvanic Rounds) carry their own
/// per-shot Mana cost; when a firing effect has 0 own cost and its sibling
/// CrossbowAmmoSkill carries the cost (pre-1.0 rules), the Mana cost is
/// inherited from the ammo sibling and paid once per magazine reload cycle.
#[test]
fn crossbow_firing_skill_inherits_ammo_sibling_mana_cost() {
    let data = load_build_data();
    let build = Build::new()
        .with_character(CharacterIdentity {
            level: 80,
            class_name: "Mercenary".into(),
            ascendancy_name: String::new(),
        })
        .add_socket_group(
            SocketGroup::new()
                .with_slot("weapon1")
                .with_gem("Metadata/Items/Gem/SkillGemShockburstRounds")
                .with_gem_skill("GalvanicRoundsAmmoPlayer", 20),
        )
        .set_item(EquipmentSlot::Weapon1, bare_weapon("Makeshift Crossbow"));
    let out = calculate_with_data(&build, &data, &opts()).expect("calculate");
    let expected_mana_cost = f64::from(
        data.granted_effect_levels["GalvanicRoundsPlayer"][19]
            .cost_amounts
            .first()
            .copied()
            .expect("GalvanicRoundsPlayer lv20 mana cost"),
    );
    assert!(expected_mana_cost > 0.0);
    // In 1.0+, GalvanicRoundsPlayer level 20 carries its own Mana cost, paid per shot.
    assert_eq!(
        out.mana_cost, expected_mana_cost,
        "should use lv20 firing skill mana cost"
    );
    assert!(
        (out.mana_per_second_cost - expected_mana_cost * out.effective_action_rate).abs() < 1e-3,
        "1.0 per-second mana cost should pay per shot at effective rate: {} vs {}",
        out.mana_per_second_cost,
        expected_mana_cost * out.effective_action_rate
    );

    // Legacy pre-1.0 data shape: firing skill has 0 own cost and inherits the
    // sibling CrossbowAmmoSkill's Mana cost, paid once per reload cycle.
    let mut legacy = data.clone();
    std::sync::Arc::make_mut(&mut legacy.constants).poe_1_0_enemy_rules = false;
    legacy
        .granted_effects
        .get_mut("GalvanicRoundsAmmoPlayer")
        .expect("GalvanicRoundsAmmoPlayer")
        .cost_types = vec![0];
    legacy
        .granted_effect_levels
        .get_mut("GalvanicRoundsAmmoPlayer")
        .expect("GalvanicRoundsAmmoPlayer levels")[19]
        .cost_amounts = vec![44];
    legacy
        .granted_effect_levels
        .get_mut("GalvanicRoundsPlayer")
        .expect("GalvanicRoundsPlayer levels")[19]
        .cost_amounts
        .clear();
    legacy.reset_derived_indexes();
    let legacy_out = calculate_with_data(&build, &legacy, &opts()).expect("legacy calculate");
    assert_eq!(
        legacy_out.mana_cost, 44.0,
        "should inherit lv20 ammo mana cost when firing skill has 0 own cost"
    );
    assert!(
        legacy_out.mana_per_second_cost > 0.0
            && legacy_out.mana_per_second_cost < 44.0 * legacy_out.action_rate,
        "per-second mana cost should divide by the reload cycle: {}",
        legacy_out.mana_per_second_cost
    );
}

/// Fresh Clip II in 1.0.0.1 scales crossbow damage by 2% MORE per bolt reloaded
/// in the past 4 seconds (computed from the reload cycle by default, and
/// overridable via `BoltsReloadedPastFourSeconds`).
#[test]
fn fresh_clip_scales_crossbow_damage_and_respects_override() {
    let data = load_build_data();
    let mut effective_opts = opts();
    effective_opts.mode_effective = true;

    let base_build = crossbow_build();
    let bare = calculate_with_data(&base_build, &data, &effective_opts).expect("bare");

    let mut fresh_build = base_build;
    fresh_build.socket_groups[0] = fresh_build.socket_groups[0]
        .clone()
        .with_gem_skill("SupportFreshClipPlayerTwo", 1);
    let with_fresh = calculate_with_data(&fresh_build, &data, &effective_opts).expect("fresh");
    assert!(
        with_fresh.dps > bare.dps * 1.05,
        "Fresh Clip II should increase crossbow DPS via computed bolts reloaded: {} vs {}",
        with_fresh.dps,
        bare.dps
    );

    fresh_build
        .config
        .multipliers
        .insert("BoltsReloadedPastFourSeconds".into(), 25.0);
    let overridden = calculate_with_data(&fresh_build, &data, &effective_opts).expect("override");
    // Explicit override of 25 bolts at 2% MORE each gives +50% MORE (1.50x) over bare damage
    // (ignoring small armour shift on higher hit).
    assert!(
        overridden.total_hit_avg > bare.total_hit_avg * 1.49
            && overridden.total_hit_avg < bare.total_hit_avg * 1.51,
        "override of 25 bolts should give 1.50x hit avg: {} vs {}",
        overridden.total_hit_avg,
        bare.total_hit_avg
    );
}
